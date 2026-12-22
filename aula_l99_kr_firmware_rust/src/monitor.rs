//! PC의 CPU·GPU 사용률과 온도. 관리자 권한이나 드라이버 없이 Windows가 알려 주는 값만 읽는다.
use crate::wide;
use anyhow::{Result, ensure};
use std::collections::HashMap;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::System::Performance::*;
use windows::core::PCWSTR;

/// 사용률(%)과 온도(℃). 알 수 없는 값은 0이다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load { pub cpu: u8, pub cpu_heat: u8, pub gpu: u8, pub gpu_heat: u8 }

pub struct Monitor { query: PDH_HQUERY, cpu: PDH_HCOUNTER, gpu: PDH_HCOUNTER, heat: PDH_HCOUNTER }
impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Monitor {
    /// 사용률은 두 번 읽은 사이의 값이라, 첫 `read`는 잠시 뒤에 한다.
    pub fn new() -> Result<Self> {
        let mut query = PDH_HQUERY::default();
        ensure!(unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } == 0, "PC 상태를 읽을 수 없습니다.");
        // 없는 항목은 빈 값으로 두고, 읽을 때 0이 된다.
        let add = |path: &str| {
            let (path, mut counter) = (wide(path), PDH_HCOUNTER::default());
            unsafe { PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) };
            counter
        };
        let monitor = Self {
            query,
            cpu: add(r"\Processor Information(_Total)\% Processor Utility"),
            gpu: add(r"\GPU Engine(*)\Utilization Percentage"),
            heat: add(r"\Thermal Zone Information(*)\Temperature"),
        };
        unsafe { PdhCollectQueryData(query) };
        Ok(monitor)
    }

    pub fn read(&self) -> Load {
        unsafe { PdhCollectQueryData(self.query) };
        let largest = |values: Vec<(String, f64)>| values.into_iter().map(|v| v.1).fold(0.0, f64::max);
        let kelvin = largest(values(self.heat));
        Load {
            cpu: byte(largest(values(self.cpu)), 100.0),
            cpu_heat: byte(kelvin - 273.0, 150.0),
            gpu: byte(busiest(values(self.gpu)), 100.0),
            gpu_heat: byte(gpu_heat(), 150.0),
        }
    }
}

fn byte(value: f64, most: f64) -> u8 {
    value.clamp(0.0, most).round() as u8
}

fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut size, mut count) = (0, 0);
    // SAFETY: 처음 호출이 알려 준 크기만큼, 구조체에 맞게 정렬된 버퍼를 준다. 이름은 버퍼 안을 가리킨다.
    unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if size == 0 || PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
            return vec![];
        }
        std::slice::from_raw_parts(items, count as usize).iter().filter(|i| i.FmtValue.CStatus <= PDH_CSTATUS_NEW_DATA)
            .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)).collect()
    }
}

/// 프로그램마다 나뉜 값을 GPU 엔진별로 더해 가장 바쁜 엔진을 고른다. 작업 관리자와 같은 방법이다.
fn busiest(values: Vec<(String, f64)>) -> f64 {
    let mut engines = HashMap::<String, f64>::new();
    for (name, value) in values {
        if let Some(at) = name.find("luid_") {
            *engines.entry(name[at..].into()).or_default() += value;
        }
    }
    engines.into_values().fold(0.0, f64::max)
}

/// 그래픽 드라이버가 알려 주는 온도. 내장 그래픽은 대개 0이다.
fn gpu_heat() -> f64 {
    let mut found = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut all = D3DKMT_ENUMADAPTERS2 { NumAdapters: found.len() as u32, pAdapters: found.as_mut_ptr() };
    // SAFETY: 배열의 길이를 함께 넘기고, 받은 어댑터는 모두 닫는다.
    unsafe {
        if D3DKMTEnumAdapters2(&mut all).is_err() {
            return 0.0;
        }
        found.iter().take(all.NumAdapters as usize).map(|adapter| {
            let mut data = D3DKMT_ADAPTER_PERFDATA::default();
            let mut query = D3DKMT_QUERYADAPTERINFO {
                hAdapter: adapter.hAdapter, Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: (&raw mut data).cast(), PrivateDriverDataSize: size_of_val(&data) as u32,
            };
            let read = D3DKMTQueryAdapterInfo(&mut query).is_ok();
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter });
            if read { data.Temperature as f64 / 10.0 } else { 0.0 }
        }).fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_programs_per_engine() {
        let v = |name: &str, value| (name.to_owned(), value);
        let all = vec![
            v("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 10.0), v("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 15.0),
            v("pid_2_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", 20.0), v("pid_2_luid_0x0_0x2_phys_0_eng_0_engtype_3D", 5.0),
        ];
        assert_eq!(busiest(all), 25.0);
        assert_eq!((byte(-3.0, 100.0), byte(130.0, 100.0), byte(f64::NAN, 100.0)), (0, 100, 0));
    }

    /// 어느 PC에서든 읽기가 실패하지 않고 범위 안의 값이 나온다.
    #[test]
    fn reads_this_pc() {
        let monitor = Monitor::new().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let load = monitor.read();
        println!("{load:?}");
        assert!(load.cpu <= 100 && load.gpu <= 100 && load.cpu_heat <= 150 && load.gpu_heat <= 150);
    }
}
