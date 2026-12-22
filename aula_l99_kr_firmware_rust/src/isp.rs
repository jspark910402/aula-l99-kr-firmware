//! 키보드에 적용: 화면 저장소에서 지금 설정과 다른 블록만 찾아 새로 기록한다.
//!
//! 명령은 제조사 업데이터(HFD_ISP_TOOL_V1.31.exe)를 실행하지 않고 분석해 확인했다. 화면을
//! 끈 상태에서만 응답한다. 명령은 64바이트로 채워 보내고(페이지 기록만 제외) 응답은 63바이트다.
//!
//! | 명령 | 내용 | 응답 |
//! |---|---|---|
//! | `4B` | 단계(30, 32), "LT", 시각, CRC, `E8 17 00 00 08` | `4B`, 보낸 8바이트+컨트롤러 번호+"POTL"의 CRC |
//! | `6D 01` | 플래시 자리(0, 1) | `7D`, 플래시 번호 |
//! | `6F` | 플래시 크기 구분(128MB 이상은 2) | `7F` |
//! | `6E` | 주소, 길이, 기대하는 CRC, 이 명령의 CRC | `7E`, 30(진행) · 31(같음) · 32(다름), 값 |
//! | `6C` | 주소, 0과 1을 번갈아, 길이, 내용, 이 명령의 CRC | `7C`, 결과(1 이하면 성공) |
//!
//! 숫자는 모두 리틀 엔디언이고 CRC는 `layout::crc`다.
use crate::{layout::{self, BASE, CAPACITY, MEDIA, crc}, serial::{Channel, Port, Progress}, theme::Theme};
use anyhow::{Context, Result, bail, ensure};
use image::RgbaImage;
use std::{ops::Range, path::Path, time::{Duration, Instant, SystemTime}};

/// L99 화면이 속한 LT168 계열의 번호.
const CONTROLLERS: [u32; 2] = [0x1971_168A, 0x1971_168B];
/// W25N01GV: 2048바이트 페이지, 128KB 블록, 128MB.
const FLASH: u32 = 0x00EF_AA21;
const PAGE: usize = 2048;
const BLOCK: usize = 0x2_0000;
/// 이 프로그램이 바꾸는 부분은 모두 이 앞에 있다. 이 뒤에는 절대 기록하지 않는다.
const OURS: usize = BASE + CAPACITY;

struct Isp<C>(C);

impl<C: Channel> Isp<C> {
    /// 컨트롤러와 플래시가 L99의 것인지 확인하고 기록할 수 있는 상태로 만든다.
    fn open(channel: C) -> Result<Self> {
        let mut isp = Self(channel);
        isp.0.clear()?;
        for step in [0x30, 0x32] {
            isp.greet(step)?;
        }
        // 업데이터처럼 첫 자리에서 못 찾으면 둘째 자리를 본다.
        if isp.flash_id(0).ok() != Some(FLASH) {
            ensure!(isp.flash_id(1)? == FLASH, "L99에 쓰이는 저장 장치가 아니어서 멈췄습니다. 바뀐 것은 없습니다.");
        }
        isp.ask(&[0x6f, 2], 0x7f, Duration::from_secs(4))?;
        Ok(isp)
    }

    fn greet(&mut self, step: u8) -> Result<()> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() as u32;
        let hello = [&[0x4b, step, b'L', b'T'][..], &now.to_le_bytes()].concat();
        let mut command = sealed(hello.clone());
        command.extend([0xe8, 0x17, 0, 0, 0x08]);
        let reply = self.ask(&command, 0x4b, Duration::from_secs(4))?;
        let known = CONTROLLERS.iter().any(|id| crc(&[&hello, &id.to_le_bytes()[..], b"POTL"].concat()) == word(&reply, 1));
        ensure!(known, "L99 화면이 아닌 장치가 응답해 멈췄습니다. 바뀐 것은 없습니다.");
        Ok(())
    }

    fn flash_id(&mut self, place: u8) -> Result<u32> {
        Ok(word(&self.ask(&[0x6d, 1, place], 0x7d, Duration::from_secs(4))?, 1))
    }

    /// 저장된 내용이 `expected`와 같은가.
    fn holds(&mut self, range: Range<usize>, expected: u32, progress: &mut dyn FnMut(f64)) -> Result<bool> {
        let mut command = vec![0x6e];
        for value in [range.start as u32, range.len() as u32, expected] {
            command.extend(value.to_le_bytes());
        }
        self.command(&sealed(command))?;
        let deadline = Instant::now() + Duration::from_secs(60 + 2 * (range.len() as u64 >> 20));
        while Instant::now() < deadline {
            let reply = self.reply(0x7e, Duration::from_secs(5))?;
            let value = word(&reply, 2);
            match reply[1] {
                0x30 => progress((value as f64 / range.len() as f64).min(1.0)),
                0x31 if value == expected => return Ok(true),
                0x32 if value != expected => return Ok(false),
                _ => bail!("키보드가 앞뒤가 맞지 않는 검사 결과를 보냈습니다."),
            }
        }
        bail!("키보드의 검사가 끝나지 않습니다. 키보드를 껐다 켠 뒤 다시 해 주세요.")
    }

    fn write(&mut self, at: usize, data: &[u8], progress: &mut dyn FnMut(f64)) -> Result<()> {
        for (i, page) in data.chunks(PAGE).enumerate() {
            let mut command = vec![0x6c];
            command.extend(((at + i * PAGE) as u32).to_le_bytes());
            command.push(i as u8 & 1);
            command.extend((page.len() as u16).to_le_bytes());
            command.extend(page);
            self.0.send(&sealed(command))?;
            let reply = self.reply(0x7c, Duration::from_secs(30))?;
            ensure!(reply[1] <= 1, "키보드가 {:#x} 자리를 저장하지 못했습니다.", at + i * PAGE);
            progress((i + 1) as f64 / data.len().div_ceil(PAGE) as f64);
        }
        Ok(())
    }

    fn ask(&mut self, command: &[u8], answer: u8, wait: Duration) -> Result<[u8; 63]> {
        self.command(command)?;
        self.reply(answer, wait)
    }

    fn command(&mut self, command: &[u8]) -> Result<()> {
        let mut packet = command.to_vec();
        packet.resize(64, 0);
        self.0.send(&packet)
    }

    fn reply(&mut self, answer: u8, wait: Duration) -> Result<[u8; 63]> {
        let (mut reply, mut filled) = ([0; 63], 0);
        let deadline = Instant::now() + wait;
        while filled < reply.len() {
            ensure!(Instant::now() < deadline, "키보드가 답하지 않습니다. USB 모드에서 Fn+스페이스를 길게 눌러 화면을 끈 상태인지 봐 주세요.");
            filled += self.0.receive(&mut reply[filled..])?;
        }
        ensure!(reply[0] == answer, "키보드가 알 수 없는 답을 보내 멈췄습니다.");
        Ok(reply)
    }
}

fn word(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// 명령 끝에 그 명령의 CRC를 붙인다.
fn sealed(mut command: Vec<u8>) -> Vec<u8> {
    command.extend(crc(&command).to_le_bytes());
    command
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// 새로 기록한 바이트 수.
    Written(usize),
    AlreadySame,
}

/// 키보드의 `image` 앞부분(`OURS`까지)에서 다른 블록을 찾는다. 여덟 개씩 묶어 보고, 다른 묶음만 하나씩 본다.
fn changed<C: Channel>(isp: &mut Isp<C>, image: &[u8], progress: &mut dyn FnMut(f64)) -> Result<Vec<Range<usize>>> {
    const GROUP: usize = 8 * BLOCK;
    let mut found: Vec<Range<usize>> = vec![];
    for start in (0..OURS).step_by(GROUP) {
        let group = start..(start + GROUP).min(OURS);
        if !isp.holds(group.clone(), crc(&image[group.clone()]), &mut |_| {})? {
            for at in group.clone().step_by(BLOCK) {
                let block = at..at + BLOCK;
                if isp.holds(block.clone(), crc(&image[block.clone()]), &mut |_| {})? {
                    continue;
                }
                match found.last_mut() {
                    Some(last) if last.end == at => last.end = block.end,
                    _ => found.push(block),
                }
            }
        }
        progress(group.end as f64 / OURS as f64);
    }
    Ok(found)
}

/// 키보드의 내용을 `image`와 같게 만든다. 사용자의 사진·GIF(`MEDIA`)는 읽지도 쓰지도 않는다.
fn update<C: Channel>(isp: &mut Isp<C>, image: &[u8], progress: Progress) -> Result<Outcome> {
    let places = changed(isp, image, &mut |x| progress("바뀐 부분 찾는 중", x * 20.0))?;
    if places.is_empty() {
        progress("바뀐 부분 없음", 100.0);
        return Ok(Outcome::AlreadySame);
    }
    // 버튼과 메뉴 그림만 바뀌었으면 바로 뒤 블록만 본다. 화면 구성까지 바꿀 때는 기록하지 않을
    // 나머지도 이 화면과 짝이 맞아야 한다.
    let next = OURS..OURS + BLOCK;
    let rest = if places[0].start >= BASE { vec![next.clone()] } else { vec![OURS..MEDIA.start, MEDIA.end..image.len()] };
    let total: usize = rest.iter().map(Range::len).sum();
    let mut seen = 0;
    for range in rest {
        let same = isp.holds(range.clone(), crc(&image[range.clone()]), &mut |x| {
            progress("나머지 화면 확인 중", 20.0 + (seen as f64 + x * range.len() as f64) / total as f64 * 15.0);
        })?;
        ensure!(same, "키보드에 든 화면이 이 프로그램이 넣은 것과 달라서 아무것도 바꾸지 않았습니다. 처음 한 번은 업데이터로 전체 적용을 해 주세요.");
        seen += range.len();
    }

    let bytes = places.iter().map(Range::len).sum();
    let mut write = || {
        let mut written = 0;
        for place in &places {
            isp.write(place.start, &image[place.clone()], &mut |x| {
                progress("바뀐 부분 넣는 중", 35.0 + (written as f64 + x * place.len() as f64) / bytes as f64 * 45.0);
            })?;
            written += place.len();
        }
        let next_same = isp.holds(next.clone(), crc(&image[next.clone()]), &mut |_| {})?;
        let same = isp.holds(0..OURS, crc(&image[..OURS]), &mut |x| progress("넣은 내용 확인 중", 80.0 + x * 20.0))?;
        ensure!(next_same && same, "넣은 뒤 다시 확인하니 내용이 다릅니다.");
        Ok(())
    };
    write().context("화면을 바꾸던 중 멈췄습니다. 키보드를 껐다 켜고 화면을 끈 뒤 다시 적용하면 남은 부분을 채웁니다. 그래도 안 되면 업데이터로 전체 적용을 해 주세요.\n\n원인")?;
    progress("넣은 내용 확인 중", 100.0);
    Ok(Outcome::Written(bytes))
}

/// 연결된 키보드를 지금 설정과 같게 만든다.
pub fn apply(root: &Path, theme: &Theme, pictures: &[RgbaImage], progress: Progress) -> Result<Outcome> {
    let port = Port::find()?; // 화면 파일을 만드는 동안 기다리게 하지 않고 연결부터 본다.
    let image = layout::compose(root, theme, pictures)?;
    update(&mut Isp::open(port)?, &image, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::LazyLock;

    const END: usize = MEDIA.end + 5 * PAGE + 4;

    /// 업데이터를 분석한 규칙대로 답하는 키보드. 답은 조각내서 보낸다.
    struct Keyboard { flash: Vec<u8>, out: Vec<u8>, sent: Vec<Vec<u8>>, controller: u32, flash_ids: [u32; 2], refuse_page: Option<usize>, spoil: Option<usize> }
    impl Keyboard {
        fn new(flash: Vec<u8>) -> Self {
            Self { flash, out: vec![], sent: vec![], controller: CONTROLLERS[1], flash_ids: [0, FLASH], refuse_page: None, spoil: None }
        }
        fn answer(&mut self, head: &[u8], value: u32) {
            let mut reply = [head, &value.to_le_bytes()].concat();
            reply.resize(63, 0);
            self.out.extend(reply);
        }
        fn pages(&self) -> Vec<&Vec<u8>> { self.sent.iter().filter(|p| p[0] == 0x6c).collect() }
    }
    impl Channel for Keyboard {
        fn send(&mut self, p: &[u8]) -> Result<()> {
            self.sent.push(p.to_vec());
            if p[0] != 0x6c { assert_eq!(p.len(), 64); }
            match p[0] {
                0x4b => {
                    assert_eq!((&p[2..4], word(p, 8), &p[12..17]), (&b"LT"[..], crc(&p[..8]), &[0xe8, 0x17, 0, 0, 8][..]));
                    let value = crc(&[&p[..8], &self.controller.to_le_bytes(), b"POTL"].concat());
                    self.answer(&[0x4b], value);
                }
                0x6d => self.answer(&[0x7d], self.flash_ids[p[2] as usize]),
                0x6f => { assert_eq!(p[1], 2); self.answer(&[0x7f], 0) }
                0x6e => {
                    assert_eq!(word(p, 13), crc(&p[..13]));
                    let (at, len, expected) = (word(p, 1) as usize, word(p, 5) as usize, word(p, 9));
                    let value = crc(&self.flash[at..at + len]);
                    self.answer(&[0x7e, 0x30], len as u32 / 2);
                    self.answer(&[0x7e, if value == expected { 0x31 } else { 0x32 }], value);
                }
                0x6c => {
                    let (body, seal) = p.split_at(p.len() - 4);
                    assert_eq!(word(seal, 0), crc(body));
                    let refused = self.refuse_page == Some(self.pages().len());
                    if !refused {
                        let at = word(p, 1) as usize;
                        self.flash[at..at + body.len() - 8].copy_from_slice(&body[8..]);
                        if let Some(at) = self.spoil { self.flash[at] ^= 1; self.spoil = None; }
                    }
                    self.answer(&[0x7c, if refused { 2 } else { 0 }], 0);
                }
                other => panic!("보내면 안 되는 명령 {other:02x}"),
            }
            Ok(())
        }
        fn receive(&mut self, buffer: &mut [u8]) -> Result<usize> {
            let n = buffer.len().min(self.out.len()).min(20);
            buffer[..n].copy_from_slice(&self.out[..n]);
            self.out.drain(..n);
            Ok(n)
        }
        fn clear(&mut self) -> Result<()> { self.out.clear(); Ok(()) }
    }

    /// 넣으려는 화면. 시험마다 다시 만들지 않는다.
    static IMAGE: LazyLock<Vec<u8>> = LazyLock::new(|| (0..END).map(|i| (i % 253) as u8).collect());

    /// `differs` 자리의 바이트만 다른 화면이 든 키보드.
    fn keyboard(differs: &[usize]) -> Keyboard {
        let mut flash = IMAGE.clone();
        differs.iter().for_each(|at| flash[*at] ^= 1);
        Keyboard::new(flash)
    }
    fn run(keyboard: Keyboard) -> (Result<Outcome>, Keyboard) {
        let mut isp = Isp::open(keyboard).unwrap();
        let mut last = 0.0;
        let result = update(&mut isp, &IMAGE, &mut |_, p| { assert!(p >= last && p <= 100.0, "{last} {p}"); last = p; });
        assert!(result.is_err() || last == 100.0);
        (result, isp.0)
    }

    #[test]
    fn only_changed_blocks_are_written() {
        // 맨 앞, 붙어 있는 두 블록, 그림 자리의 마지막 블록. 사용자 사진도 원본과 다르다.
        let photo = MEDIA.start + 77;
        let (result, after) = run(keyboard(&[5, 9 * BLOCK + 1, 10 * BLOCK, OURS - 1, photo]));
        assert_eq!(result.unwrap(), Outcome::Written(4 * BLOCK));
        assert_eq!(after.flash.iter().zip(IMAGE.iter()).position(|(a, b)| a != b), Some(photo), "사진은 그대로다");
        let expected = [0, 9, 10, OURS / BLOCK - 1].into_iter().flat_map(|b| (0..BLOCK / PAGE).map(move |i| b * BLOCK + i * PAGE));
        let pages = after.pages();
        assert!(pages.iter().map(|p| word(p, 1) as usize).eq(expected));
        for (i, p) in pages.iter().enumerate() {
            assert_eq!((p[5] as usize, &p[6..8], p.len()), (i % 2, &[0, 8][..], PAGE + 12));
        }
        let (again, after) = run(Keyboard::new(after.flash));
        assert!(again.unwrap() == Outcome::AlreadySame && after.pages().is_empty());
    }

    #[test]
    fn another_screen_is_left_alone() {
        // 화면 구성을 바꿔야 하는데 기록하지 않는 곳이 다르거나, 그림 바로 뒤가 다르다.
        for differs in [[0, OURS + 3 * BLOCK], [0, END - 1], [BASE, OURS]] {
            let (result, after) = run(keyboard(&differs));
            assert!(result.is_err() && after.pages().is_empty(), "{differs:x?}");
        }
    }

    #[test]
    fn damage_and_refusal_are_reported() {
        for at in [0x100, BASE, OURS + 5] {
            let (result, _) = run(Keyboard { spoil: Some(at), ..keyboard(&[BASE + 9]) });
            assert!(result.is_err(), "{at:#x}");
        }
        let (result, after) = run(Keyboard { refuse_page: Some(5), ..keyboard(&[BASE]) });
        assert!(result.is_err() && after.pages().len() == 5);
        // 다시 적용하면 끝까지 채운다.
        let (result, after) = run(Keyboard::new(after.flash));
        assert!(result.is_ok() && after.flash == *IMAGE);
    }

    #[test]
    fn only_the_l99_screen_is_accepted() {
        let open = |controller, flash_ids| Isp::open(Keyboard { controller, flash_ids, ..Keyboard::new(vec![]) }).is_ok();
        assert!(open(CONTROLLERS[0], [FLASH, 0]) && open(CONTROLLERS[1], [0, FLASH]));
        assert!(!open(0x1971_268A, [FLASH, FLASH]) && !open(CONTROLLERS[1], [0xEF4018, 0xEF4018]));
    }
}
