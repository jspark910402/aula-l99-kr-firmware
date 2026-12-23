//! 키보드 화면의 USB 시리얼 통로. 사진·GIF 전송(`panel`)과 화면 적용(`isp`)이 함께 쓴다.
use anyhow::{Context, Result, bail};
use serialport::{ClearBuffer, SerialPort, SerialPortType};
use std::{io::{ErrorKind, Read, Write}, time::{Duration, Instant}};

/// 단계 이름과 진행률(%).
pub type Progress<'a> = &'a mut dyn FnMut(&str, f64);

/// 바이트를 주고받는 통로. 시험에서는 흉내 낸 키보드로 바꾼다.
pub trait Channel {
    /// 모두 내보낸 뒤 돌아온다.
    fn send(&mut self, data: &[u8]) -> Result<()>;
    /// 잠깐 기다려 도착한 만큼 읽는다. 아직 없으면 0이다.
    fn receive(&mut self, buffer: &mut [u8]) -> Result<usize>;
    /// 전에 온 응답을 버린다.
    fn clear(&mut self) -> Result<()>;
}

pub struct Port {
    line: Box<dyn SerialPort>,
    /// 키보드가 이만큼 받지 않으면 포기한다.
    patience: Duration,
}

impl Port {
    const POLL: Duration = Duration::from_millis(50);
    const SEND: Duration = Duration::from_secs(3);
    const BUSY: Duration = Duration::from_millis(500);

    /// 연결된 L99 화면을 찾아 연다. 제조사 업데이터처럼 115200 8N1, 흐름 제어 없음이다.
    pub fn find() -> Result<Self> {
        crate::player::release();
        Self::open(Self::SEND)
    }

    /// `player`가 열어 둔 통로를 그대로 두고 연다.
    pub(crate) fn open(patience: Duration) -> Result<Self> {
        let mut names = serialport::available_ports()?.into_iter().filter_map(|port| match port.port_type {
            SerialPortType::UsbPort(usb) if (usb.vid, usb.pid) == (0xeeef, 0x268a) => Some(port.port_name),
            _ => None,
        });
        let Some(name) = names.next() else {
            bail!("키보드 화면이 PC에 잡히지 않습니다. 유선으로 연결하고 USB 모드인지 봐 주세요. 방금 화면을 껐다면 몇 초 뒤에 다시 해 주세요.");
        };
        if names.next().is_some() {
            bail!("L99가 두 대 이상 연결되어 있습니다. 적용할 한 대만 남겨 주세요.");
        }
        // 노래 제목을 보내는 짧은 순간과 겹칠 수 있어 조금 기다려 본다.
        let started = Instant::now();
        let mut line = loop {
            match serialport::new(&name, 115_200).timeout(Self::POLL).open() {
                Err(_) if started.elapsed() < Self::BUSY => std::thread::sleep(Self::POLL),
                opened => break opened,
            }
        }.with_context(|| format!("{name}을 다른 프로그램이 쓰고 있습니다. AULA 프로그램과 업데이터를 닫아 주세요."))?;
        line.write_data_terminal_ready(true)?;
        line.write_request_to_send(true)?;
        Ok(Self { line, patience })
    }
}

impl Channel for Port {
    fn send(&mut self, data: &[u8]) -> Result<()> {
        const LOST: &str = "키보드 화면이 값을 받지 않습니다. 케이블을 뺐다 꽂은 뒤 다시 해 주세요.";
        self.line.set_timeout(self.patience)?;
        self.line.write_all(data).context(LOST)?;
        self.line.set_timeout(Self::POLL)?;
        let started = Instant::now();
        while self.line.bytes_to_write().context(LOST)? > 0 {
            if started.elapsed() > self.patience {
                bail!(LOST);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> Result<usize> {
        match self.line.read(buffer) {
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(0),
            read => read.context("키보드의 응답을 읽던 중 연결이 끊겼습니다."),
        }
    }

    fn clear(&mut self) -> Result<()> {
        Ok(self.line.clear(ClearBuffer::All)?)
    }
}
