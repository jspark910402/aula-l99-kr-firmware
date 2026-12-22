//! 배경·사진 액자·GIF 전송. 제조사 프로그램과 같은 방식이라 화면을 켠 채로 보낸다.
//!
//! 패킷은 `5A A5`, 뒤에 남은 길이(24비트 BE), 명령, 주소(BE), 내용, CRC16이다. 128KB마다
//! 저장 명령을 보내고, 기기가 돌려주는 CRC32로 방금 기록한 내용을 확인한다.
use crate::{keep, layout::crc, media::{Media, Slot}, pixels::crc16, serial::{Channel, Port, Progress}};
use anyhow::{Context, Result, bail, ensure};
use std::{path::Path, time::{Duration, Instant}};

const CHUNK: usize = 2048;
const REGION: usize = 0x2_0000;
const WRITE: u8 = 0x64;
const COMMIT: u8 = 0x66;
const REPLY: Duration = Duration::from_secs(10);

fn packet(command: u8, address: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![command];
    body.extend(address.to_be_bytes());
    body.extend(payload);
    let check = crc16(&body);
    let mut out = vec![0x5a, 0xa5];
    out.extend(&(body.len() as u32 + 2).to_be_bytes()[1..]);
    out.extend(body);
    out.extend(check.to_le_bytes());
    out
}

/// 응답 조각을 모은다. 응답 길이는 한 바이트다.
#[derive(Default)]
struct Replies(Vec<u8>);

impl Replies {
    /// 온전한 응답 하나의 본문(명령부터 CRC 앞까지).
    fn next(&mut self) -> Result<Option<Vec<u8>>> {
        const BAD: &str = "키보드가 알 수 없는 답을 보내 멈췄습니다.";
        if self.0.len() < 3 {
            return Ok(None);
        }
        let size = self.0[2] as usize;
        ensure!(self.0[..2] == [0x5a, 0xa5] && size >= 4, BAD);
        if self.0.len() < 3 + size {
            return Ok(None);
        }
        let reply: Vec<u8> = self.0.drain(..3 + size).skip(3).collect();
        let (body, check) = reply.split_at(size - 2);
        ensure!(crc16(body).to_le_bytes() == check, BAD);
        Ok(Some(body.to_vec()))
    }
}

/// 한 패킷을 보내고, 같은 명령·주소에 대한 결과를 받는다.
fn exchange(link: &mut impl Channel, replies: &mut Replies, command: u8, address: u32, payload: &[u8]) -> Result<Vec<u8>> {
    link.send(&packet(command, address, payload))?;
    let expected = [&[command][..], &address.to_be_bytes()].concat();
    let deadline = Instant::now() + REPLY;
    while Instant::now() < deadline {
        while let Some(reply) = replies.next()? {
            if let Some(result) = reply.strip_prefix(&expected[..]) {
                return Ok(result.to_vec());
            }
            // 먼저 오는 짧은 접수 응답. 다른 명령의 알림은 무시한다.
            ensure!(reply[0] != command || reply[1..] == [0xff], "기기가 전송을 거부했습니다.");
        }
        let mut buffer = [0; 256];
        let n = link.receive(&mut buffer)?;
        replies.0.extend(&buffer[..n]);
    }
    bail!("키보드가 답하지 않습니다. 키보드 화면이 켜진 상태인지 봐 주세요.")
}

/// 고른 자리에만 기록한다. 오류가 나면 바로 멈추고 다시 시도하지 않는다.
pub fn write(link: &mut impl Channel, slot: Slot, blob: &[u8], progress: Progress) -> Result<()> {
    ensure!(!blob.is_empty() && blob.len() <= slot.capacity(), "{} 저장 공간보다 큽니다. 키보드는 그대로입니다.", slot.name());
    link.clear()?;
    let mut replies = Replies::default();
    let mut address = slot.base();
    let mut sent = 0;
    for region in blob.chunks(REGION) {
        let start = address;
        for chunk in region.chunks(CHUNK) {
            let reply = exchange(link, &mut replies, WRITE, address, chunk)?;
            ensure!(reply == b"OK", "기기가 전송을 거부했습니다.");
            address += chunk.len() as u32;
            sent += chunk.len();
            progress("전송과 검증", sent as f64 / blob.len() as f64 * 100.0);
        }
        let reply = exchange(link, &mut replies, COMMIT, start, &(region.len() as u32).to_be_bytes())?;
        ensure!(reply == crc(region).to_be_bytes(), "기록한 내용이 보낸 내용과 다릅니다. 다시 넣어 주세요.");
    }
    Ok(())
}

/// 넣은 내용과 걸린 시간.
pub fn upload(slot: Slot, media: &Media, progress: Progress) -> Result<(Vec<u8>, Duration)> {
    let mut port = Port::find()?;
    let blob = media.blob();
    let started = Instant::now();
    write(&mut port, slot, &blob, progress)?;
    Ok((blob, started.elapsed()))
}

/// 여러 자리를 차례로 채운다. 진행률은 전체 크기를 기준으로 한다.
fn write_all(link: &mut impl Channel, pictures: &[(Slot, Vec<u8>)], progress: Progress) -> Result<()> {
    let total: usize = pictures.iter().map(|p| p.1.len()).sum();
    let mut before = 0;
    for (slot, blob) in pictures {
        write(link, *slot, blob, &mut |_, percent| {
            progress(&format!("{} 복원", slot.name()), (before as f64 + blob.len() as f64 * percent / 100.0) / total as f64 * 100.0);
        }).with_context(|| format!("{} 자리에서 멈췄습니다.", slot.name()))?;
        before += blob.len();
    }
    Ok(())
}

/// 보관한 그림을 모두 다시 넣는다.
pub fn restore(root: &Path, progress: Progress) -> Result<Duration> {
    let pictures = keep::load(root)?;
    ensure!(!pictures.is_empty(), "보관한 그림이 없습니다.");
    let mut port = Port::find()?;
    let started = Instant::now();
    write_all(&mut port, &pictures, progress)?;
    Ok(started.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn packets_match_vendor_captures() {
        // gavindi/Aula_L99_Linux wireshark_dumps/save_to_bkg_1.pcapng, save_to_gif_1.pcapng
        for (sent, address, size) in [("5aa500000b660418000000020000b160", 0x0418_0000, 0x20000u32), ("5aa500000b66042800000000cd6af41c", 0x0428_0000, 0xcd6a)] {
            assert_eq!(packet(COMMIT, address, &size.to_be_bytes()), hex(sent));
        }
        let last = hex("5aa500001264041cb000000000000000000000000033f5");
        assert_eq!(packet(WRITE, 0x041c_b000, &last[10..21]), last);
        let mut replies = Replies(hex("5aa50464ff6b305aa50964041800004f4b6b475aa50466ff6a505aa50b66041800008f85b8eed9d1"));
        for body in ["64ff", "64041800004f4b", "66ff", "66041800008f85b8ee"] {
            assert_eq!(replies.next().unwrap().unwrap(), hex(body));
        }
        assert!(replies.next().unwrap().is_none());
    }

    #[derive(Default)]
    struct Panel { flash: std::collections::BTreeMap<u32, Vec<u8>>, out: Vec<u8>, packets: usize, corrupt: bool, refuse_at: Option<usize>, silent_at: Option<usize> }
    impl Panel {
        fn reply(&mut self, body: &[u8]) {
            self.out.extend([0x5a, 0xa5, body.len() as u8 + 2]);
            self.out.extend(body);
            self.out.extend(crc16(body).to_le_bytes());
        }
    }
    impl Channel for Panel {
        fn send(&mut self, p: &[u8]) -> Result<()> {
            let (address, payload) = (u32::from_be_bytes(p[6..10].try_into().unwrap()), &p[10..p.len() - 2]);
            assert_eq!(p, packet(p[5], address, payload));
            self.packets += 1;
            self.reply(&[p[5], if self.refuse_at == Some(self.packets) { 0 } else { 0xff }]);
            let mut body = p[5..10].to_vec();
            if p[5] == WRITE {
                assert!(payload.len() <= CHUNK);
                self.flash.insert(address, payload.to_vec());
                body.extend(b"OK");
            } else {
                let size = u32::from_be_bytes(payload.try_into().unwrap());
                let stored: Vec<u8> = self.flash.range(address..address + size).flat_map(|c| c.1.clone()).collect();
                assert_eq!(stored.len(), size as usize);
                body.extend((crc(&stored) ^ self.corrupt as u32).to_be_bytes());
            }
            self.reply(&body);
            Ok(())
        }
        fn receive(&mut self, buf: &mut [u8]) -> Result<usize> {
            if self.silent_at == Some(self.packets) { bail!("끊김"); }
            let n = buf.len().min(self.out.len()).min(5);
            buf[..n].copy_from_slice(&self.out[..n]);
            self.out.drain(..n);
            Ok(n)
        }
        fn clear(&mut self) -> Result<()> { self.out.clear(); Ok(()) }
    }

    fn blob() -> Vec<u8> { (0..REGION * 2 + 5001).map(|i| (i * 7 % 251) as u8).collect() }

    #[test]
    fn session_writes_exactly_the_blob() {
        let mut link = Panel::default();
        let mut last = 0.0;
        write(&mut link, Slot::Photo, &blob(), &mut |_, p| { assert!(p >= last); last = p; }).unwrap();
        assert_eq!(last, 100.0);
        assert_eq!(*link.flash.keys().next().unwrap(), Slot::Photo.base());
        assert!(link.flash.values().flatten().copied().eq(blob()));
        assert_eq!(link.packets, 64 + 64 + 3 + 3);
    }

    #[test]
    fn restoring_fills_every_slot_in_order() {
        let pictures = [(Slot::Background, vec![1; 3000]), (Slot::Gif, blob())];
        let (mut link, mut last, mut stages) = (Panel::default(), 0.0, vec![]);
        write_all(&mut link, &pictures, &mut |stage, p| {
            assert!(p >= last);
            last = p;
            stages.push(stage.to_owned());
        }).unwrap();
        stages.dedup();
        assert_eq!((last, stages), (100.0, vec!["배경 복원".to_owned(), "GIF 복원".into()]));
        for (slot, blob) in &pictures {
            let end = slot.base() + slot.capacity() as u32;
            assert!(link.flash.range(slot.base()..end).flat_map(|c| c.1).eq(blob));
        }
        // 앞자리에서 실패하면 뒷자리는 건드리지 않는다.
        let mut link = Panel { corrupt: true, ..Default::default() };
        let error = write_all(&mut link, &pictures, &mut |_, _| {}).unwrap_err();
        assert!(error.to_string().contains("배경") && link.flash.keys().all(|a| *a < Slot::Photo.base()));
    }

    #[test]
    fn failures_stop_immediately() {
        let run = |panel: Panel| {
            let mut link = panel;
            (write(&mut link, Slot::Photo, &blob(), &mut |_, _| {}).is_err(), link.packets)
        };
        assert_eq!(run(Panel { corrupt: true, ..Default::default() }), (true, 65));
        assert_eq!(run(Panel { refuse_at: Some(7), ..Default::default() }), (true, 7));
        assert_eq!(run(Panel { silent_at: Some(9), ..Default::default() }), (true, 9));
    }

    #[test]
    fn oversized_blob_is_never_sent() {
        for slot in [Slot::Background, Slot::Photo, Slot::Gif] {
            let mut link = Panel::default();
            assert!(write(&mut link, slot, &vec![0; slot.capacity() + 1], &mut |_, _| {}).is_err());
            assert_eq!(link.packets, 0);
        }
    }
}
