//! 배경·사진 액자·GIF 전송. 제조사 프로그램과 같은 방식이라 화면을 켠 채로 보낸다.
//!
//! 패킷은 `5A A5`, 뒤에 남은 길이(24비트 BE), 명령, 주소(BE), 내용, CRC16이다. 128KB마다
//! 저장 명령을 보내고, 기기가 돌려주는 CRC32로 방금 기록한 내용을 확인한다.
use crate::{isp, keep, layout::{self, BASE, CAPACITY, OURS, crc}, media::{Media, Slot}, pixels::crc16, serial::{Channel, Port, Progress}, settings::Settings};
use anyhow::{Context, Result, bail, ensure};
use image::RgbaImage;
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
pub(crate) struct Replies(pub Vec<u8>);

impl Replies {
    /// 온전한 응답 하나의 본문(명령부터 CRC 앞까지).
    pub fn next(&mut self) -> Result<Option<Vec<u8>>> {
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
    exchange_within(REPLY, link, replies, command, address, payload)
}

fn exchange_within(wait: Duration, link: &mut impl Channel, replies: &mut Replies, command: u8, address: u32, payload: &[u8]) -> Result<Vec<u8>> {
    link.send(&packet(command, address, payload))?;
    let expected = [&[command][..], &address.to_be_bytes()].concat();
    let deadline = Instant::now() + wait;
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

/// 켜진 화면이 명령을 처리하고 있는지 저장된 그림의 검사값을 물어 확인한다. 아무것도 쓰지 않는다.
///
/// 변수를 읽는 명령(0x03)에는 실제 키보드가 답하지 않는다. 검사값 물음은 화면이 켜져 있으면 늘 답한다.
pub(crate) fn ping(link: &mut impl Channel) -> Result<()> {
    const ANSWER: Duration = Duration::from_millis(500);
    let mut asked = Ok(());
    // 화면을 그리는 동안 온 물음은 버려질 수 있어 한 번 더 묻는다.
    for _ in 0..2 {
        link.clear()?;
        asked = exchange_within(ANSWER, link, &mut Replies::default(), COMMIT, BASE as u32, &(REGION as u32).to_be_bytes()).map(drop);
        if asked.is_ok() {
            break;
        }
    }
    asked.context("키보드 화면이 답하지 않습니다. 화면이 켜져 있는데도 계속 나오면 케이블을 뺐다 꽂아 주세요.")
}

/// 고른 자리에만 기록한다. 오류가 나면 바로 멈추고 다시 시도하지 않는다.
pub fn write(link: &mut impl Channel, slot: Slot, blob: &[u8], progress: Progress) -> Result<()> {
    ensure!(!blob.is_empty() && blob.len() <= slot.capacity(), "{} 저장 공간보다 큽니다. 키보드는 그대로입니다.", slot.name());
    link.clear()?;
    let mut replies = Replies::default();
    for (i, region) in blob.chunks(REGION).enumerate() {
        write_region(link, &mut replies, slot.base() as usize + i * REGION, region, &mut |sent| {
            progress("전송과 검증", (i * REGION + sent) as f64 / blob.len() as f64 * 100.0);
        })?;
    }
    Ok(())
}

/// 지우기 단위 하나를 새로 쓰고 확인한다. `at`은 그 단위의 처음이어야 한다.
fn write_region(link: &mut impl Channel, replies: &mut Replies, at: usize, region: &[u8], sent: &mut dyn FnMut(usize)) -> Result<()> {
    for (i, chunk) in region.chunks(CHUNK).enumerate() {
        let reply = exchange(link, replies, WRITE, (at + i * CHUNK) as u32, chunk)?;
        ensure!(reply == b"OK", "기기가 전송을 거부했습니다.");
        sent(i * CHUNK + chunk.len());
    }
    let reply = exchange(link, replies, COMMIT, at as u32, &(region.len() as u32).to_be_bytes())?;
    ensure!(reply == crc(region).to_be_bytes(), "기록한 내용이 보낸 내용과 다릅니다. 다시 넣어 주세요.");
    Ok(())
}

/// 화면을 켠 채 버튼 그림을 바꾸려 한 결과.
#[derive(Debug, PartialEq)]
pub enum Quick {
    Written(usize),
    AlreadySame,
    /// 배열이나 테마처럼 화면이 켜진 동안에는 쓸 수 없는 부분이 다르다. 바뀐 것은 없다.
    NeedsScreenOff,
    /// 이미 화면이 꺼져 있다.
    ScreenOff,
}

/// 원본에서 비어 있는 배경 자리의 둘째 블록. 펌웨어는 배경 자리에 128KB보다 짧은 저장이 끝나면
/// 지금 화면을 다시 그린다. 배경으로 인정되는 것은 첫 블록의 머리말뿐이라 고른 배경은 바뀌지 않는다.
const REDRAW: usize = 0x0414_0000;

/// 구성이 이미 같을 때만 버튼 그림을 바꾼다. `stock`은 원본, `image`는 넣으려는 화면이다.
///
/// 저장 명령은 앞에서 쓴 것이 없어도 그 자리의 CRC를 돌려주므로 확인에도 쓴다.
/// 128KB를 통째로 물으면 다른 일은 일어나지 않는다.
fn swap_pictures(link: &mut impl Channel, stock: &[u8], image: &[u8], progress: Progress) -> Result<Quick> {
    const PROBE: Duration = Duration::from_secs(2);
    link.clear()?;
    let mut replies = Replies::default();
    let same = |link: &mut _, replies: &mut _, wait, at: usize| -> Result<bool> {
        let found = exchange_within(wait, link, replies, COMMIT, at as u32, &(REGION as u32).to_be_bytes())?;
        Ok(found == crc(&image[at..at + REGION]).to_be_bytes())
    };
    let ours: Vec<usize> = (0..OURS).step_by(REGION).filter(|at| stock[*at..at + REGION] != image[*at..at + REGION]).collect();
    // 앞서 화면이 꺼졌는지 물은 명령이 남아 첫 물음을 놓칠 수 있어 한 번 더 묻는다.
    if let Some(first) = ours.first() && same(link, &mut replies, PROBE, *first).is_err() {
        link.clear()?;
        replies = Replies::default();
        if same(link, &mut replies, PROBE, *first).is_err() {
            return Ok(Quick::NeedsScreenOff);
        }
    }
    for (i, at) in ours.iter().enumerate() {
        if !same(link, &mut replies, REPLY, *at)? {
            return Ok(Quick::NeedsScreenOff);
        }
        progress("지금 화면 확인 중", (i + 1) as f64 / ours.len() as f64 * 40.0);
    }
    let mut places = vec![];
    for at in (BASE..BASE + CAPACITY).step_by(REGION) {
        if !same(link, &mut replies, REPLY, at)? {
            places.push(at);
        }
    }
    let bytes = places.len() * REGION;
    for (i, at) in places.iter().enumerate() {
        write_region(link, &mut replies, *at, &image[*at..at + REGION], &mut |sent| {
            progress("버튼 그림 넣는 중", 40.0 + (i * REGION + sent) as f64 / bytes as f64 * 60.0);
        }).context("버튼 그림을 넣던 중 멈췄습니다. 다시 적용하면 남은 부분을 채웁니다.")?;
    }
    if places.is_empty() {
        return Ok(Quick::AlreadySame);
    }
    // 그림은 이미 들어갔다. 다시 그리지 못해도 화면을 옮기면 새 그림이 나온다.
    let _ = write_region(link, &mut replies, REDRAW, &[0; CHUNK], &mut |_| {});
    Ok(Quick::Written(bytes))
}

/// 이름과 아이콘만 바뀌었으면 화면을 켠 채로 바꾼다.
pub fn quick(root: &Path, settings: &Settings, pictures: &[RgbaImage], progress: Progress) -> Result<Quick> {
    let (stock, image) = (layout::read_stock(root)?, layout::compose(root, settings, pictures)?);
    if isp::screen_is_off()? {
        return Ok(Quick::ScreenOff);
    }
    swap_pictures(&mut Port::find()?, &stock, &image, progress)
}

/// 넣은 내용과 걸린 시간.
pub fn upload(slot: Slot, media: &Media, progress: Progress) -> Result<(Vec<u8>, Duration)> {
    let mut port = Port::find()?;
    let blob = media.blob();
    let started = Instant::now();
    write(&mut port, slot, &blob, progress)?;
    Ok((blob, started.elapsed()))
}

/// 화면이 다시 명령을 들을 때까지 기다린다. 배경을 다 넣으면 화면을 새로 그리고, 그동안 온 명령은 버려진다.
fn settle(link: &mut impl Channel) -> Result<()> {
    const LONGEST: Duration = Duration::from_secs(15);
    let started = Instant::now();
    loop {
        match ping(link) {
            Err(e) if started.elapsed() > LONGEST => return Err(e),
            Err(_) => {}
            Ok(()) => return Ok(()),
        }
    }
}

/// 여러 자리를 차례로 채운다. 진행률은 전체 크기를 기준으로 한다.
fn write_all(link: &mut impl Channel, pictures: &[(Slot, Vec<u8>)], progress: Progress) -> Result<()> {
    let total: usize = pictures.iter().map(|p| p.1.len()).sum();
    let mut before = 0;
    for (slot, blob) in pictures {
        settle(link).and_then(|()| write(link, *slot, blob, &mut |_, percent| {
            progress(&format!("{} 복원", slot.name()), (before as f64 + blob.len() as f64 * percent / 100.0) / total as f64 * 100.0);
        })).with_context(|| format!("{} 자리에서 멈췄습니다", slot.name()))?;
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

    /// 처음 `deaf`번은 듣지 못하는 화면. 답은 실제 키보드에서 받은 것이다.
    struct Sleepy { deaf: usize, asked: usize, out: Vec<u8> }
    impl Channel for Sleepy {
        fn send(&mut self, _: &[u8]) -> Result<()> {
            self.asked += 1;
            if self.asked > self.deaf {
                self.out = hex("5aa50466ff6a505aa50b6604000000a3da4ee3ff37");
                let body = [&[COMMIT][..], &(BASE as u32).to_be_bytes(), &self.out[15..19]].concat();
                self.out.splice(10..19, body.iter().copied());
                self.out.splice(19..21, crc16(&body).to_le_bytes());
            }
            Ok(())
        }
        fn receive(&mut self, buffer: &mut [u8]) -> Result<usize> {
            std::thread::sleep(Duration::from_millis(1));
            let n = self.out.len().min(5);
            buffer[..n].copy_from_slice(&self.out.drain(..n).collect::<Vec<_>>());
            Ok(n)
        }
        fn clear(&mut self) -> Result<()> { self.out.clear(); Ok(()) }
    }

    #[test]
    fn asks_twice_whether_the_screen_is_awake() {
        for (deaf, answered, asks) in [(0, true, 1), (1, true, 2), (usize::MAX, false, 2)] {
            let mut screen = Sleepy { deaf, asked: 0, out: vec![] };
            assert_eq!((ping(&mut screen).is_ok(), screen.asked), (answered, asks));
        }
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
                assert!(stored.len() == size as usize || address as usize == BASE);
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

    /// 펌웨어를 분석한 규칙대로 답하는 켜진 화면. 낮은 주소에 쓰라는 명령에는 답하지 않는다.
    struct Awake { flash: Vec<u8>, out: Vec<u8>, writes: Vec<usize>, redraws: usize, deaf: bool, drawing: usize }
    impl Channel for Awake {
        fn send(&mut self, p: &[u8]) -> Result<()> {
            let (at, payload) = (u32::from_be_bytes(p[6..10].try_into().unwrap()) as usize, &p[10..p.len() - 2]);
            let mut body = p[5..10].to_vec();
            if self.deaf || p[5] == WRITE && at < 0x0400_0000 { return Ok(()); }
            if self.drawing > 0 {
                self.drawing -= 1;
                return Ok(());
            }
            if p[5] == WRITE {
                if at % REGION == 0 { self.flash[at..at + REGION].fill(0xff); }
                self.flash[at..at + payload.len()].copy_from_slice(payload);
                self.writes.push(at);
                body.extend(b"OK");
            } else {
                let size = u32::from_be_bytes(payload.try_into().unwrap()) as usize;
                self.redraws += (size < REGION) as usize;
                // 배경 자리가 끝나면 화면을 그리느라 다음 명령 몇 개를 듣지 못한다.
                self.drawing = if size < REGION && at < Slot::Photo.base() as usize { 3 } else { 0 };
                body.extend(crc(&self.flash[at..at + size]).to_be_bytes());
            }
            for body in [&[p[5], 0xff][..], &body] {
                self.out.extend([0x5a, 0xa5, body.len() as u8 + 2]);
                self.out.extend(body);
                self.out.extend(crc16(body).to_le_bytes());
            }
            Ok(())
        }
        fn receive(&mut self, buf: &mut [u8]) -> Result<usize> {
            let n = buf.len().min(self.out.len());
            buf[..n].copy_from_slice(&self.out[..n]);
            self.out.drain(..n);
            Ok(n)
        }
        fn clear(&mut self) -> Result<()> { self.out.clear(); Ok(()) }
    }

    #[test]
    fn names_and_icons_change_with_the_screen_on() {
        let stock = vec![0; BASE + CAPACITY];
        let mut image = stock.clone();
        image[0xA4_0000] = 1; // 배열
        image[BASE + 9] = 2;
        image[BASE + 2 * REGION] = 3;
        let mut link = Awake { flash: image.clone(), out: vec![], writes: vec![], redraws: 0, deaf: false, drawing: 0 };
        let run = |link: &mut Awake, image: &[u8]| {
            let mut last = 0.0;
            swap_pictures(link, &stock, image, &mut |_, p| { assert!(p >= last && p <= 100.0); last = p; }).unwrap()
        };
        assert_eq!((run(&mut link, &image), link.writes.len(), link.redraws), (Quick::AlreadySame, 0, 0));
        // 그림 한 장만 바뀌면 그 블록만 쓰고 화면을 다시 그린다.
        image[BASE + 2 * REGION] = 4;
        assert_eq!(run(&mut link, &image), Quick::Written(REGION));
        assert!(link.flash[..REDRAW] == image[..REDRAW] && link.flash[BASE..] == image[BASE..]);
        assert!(link.writes.iter().all(|at| *at >= BASE + 2 * REGION || *at == REDRAW));
        assert_eq!((link.writes.len(), link.redraws), (65, 1));
        // 배열도 다르거나 답이 없으면 아무것도 쓰지 않는다.
        link.writes.clear();
        image[0xA4_0000] = 7;
        image[BASE] = 7;
        assert_eq!(run(&mut link, &image), Quick::NeedsScreenOff);
        link.deaf = true;
        assert_eq!((run(&mut link, &image), link.writes.len()), (Quick::NeedsScreenOff, 0));
    }

    #[test]
    fn restoring_waits_while_the_screen_draws() {
        let pictures = [(Slot::Background, vec![1; REGION + 3000]), (Slot::Photo, vec![2; 5000]), (Slot::Gif, vec![3; 7000])];
        let mut link = Awake { flash: vec![0; BASE + CAPACITY], out: vec![], writes: vec![], redraws: 0, deaf: false, drawing: 0 };
        write_all(&mut link, &pictures, &mut |_, _| {}).unwrap();
        for (slot, blob) in &pictures {
            let at = slot.base() as usize;
            assert!(link.flash[at..at + blob.len()] == blob[..], "{}", slot.name());
        }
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
