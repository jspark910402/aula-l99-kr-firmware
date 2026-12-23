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
use crate::{layout::{self, BASE, CAPACITY, MEDIA, OURS, crc}, player::GLYPHS, serial::{Channel, Port, Progress}, settings::Settings};
use anyhow::{Context, Result, bail, ensure};
use image::RgbaImage;
use std::{ops::Range, path::Path, time::{Duration, Instant, SystemTime}};

/// L99 화면이 속한 LT168 계열의 번호.
const CONTROLLERS: [u32; 2] = [0x1971_168A, 0x1971_168B];
/// W25N01GV: 2048바이트 페이지, 128KB 블록, 128MB.
const FLASH: u32 = 0x00EF_AA21;
const PAGE: usize = 2048;
const BLOCK: usize = 0x2_0000;
const PICTURES: Range<usize> = BASE..BASE + CAPACITY;
/// `OURS` 뒤가 원본과 이보다 많이 다르면 L99가 아닐 수 있어 먼저 묻는다.
const MANY: usize = 16 << 20;

/// 사용자가 화면을 끌 때까지 기다리는 시간.
const PATIENCE: Duration = Duration::from_secs(120);

struct Isp<C>(C);

impl<C: Channel> Isp<C> {
    /// 컨트롤러와 플래시가 L99의 것인지 확인하고 기록할 수 있는 상태로 만든다.
    fn open(channel: C) -> Result<Self> {
        let mut isp = Self(channel);
        isp.0.clear()?;
        for step in [0x30, 0x32] {
            isp.greet(step, Duration::from_secs(4))?;
        }
        // 업데이터처럼 첫 자리에서 못 찾으면 둘째 자리를 본다.
        if isp.flash_id(0).ok() != Some(FLASH) {
            ensure!(isp.flash_id(1)? == FLASH, "L99에 쓰이는 저장 장치가 아니어서 멈췄습니다. 바뀐 것은 없습니다.");
        }
        isp.ask(&[0x6f, 2], 0x7f, Duration::from_secs(4))?;
        Ok(isp)
    }

    /// 화면이 꺼져 명령을 받을 수 있는가.
    fn ready(&mut self) -> bool {
        self.0.clear().is_ok() && self.greet(0x30, Duration::from_millis(700)).is_ok()
    }

    fn greet(&mut self, step: u8, wait: Duration) -> Result<()> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() as u32;
        let hello = [&[0x4b, step, b'L', b'T'][..], &now.to_le_bytes()].concat();
        let mut command = sealed(hello.clone());
        command.extend([0xe8, 0x17, 0, 0, 0x08]);
        let reply = self.ask(&command, 0x4b, wait)?;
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
    /// 넣어야 할 바이트 수가 너무 많아 아무것도 바꾸지 않았다.
    VeryDifferent(usize),
}

/// `area`에서 키보드의 내용이 `image`와 다른 블록을 찾는다. 여덟 개씩 묶어 보고, 다른 묶음만 하나씩 본다.
/// `area`가 블록 중간에서 시작하면 그 뒤만 비교하고, 다르면 블록 전체를 돌려준다.
fn changed<C: Channel>(isp: &mut Isp<C>, image: &[u8], area: Range<usize>, progress: &mut dyn FnMut(f64)) -> Result<Vec<Range<usize>>> {
    const GROUP: usize = 8 * BLOCK;
    let mut same = |start: usize, len: usize| {
        let part = start.max(area.start)..(start + len).min(area.end);
        isp.holds(part.clone(), crc(&image[part]), &mut |_| {})
    };
    let mut found: Vec<Range<usize>> = vec![];
    for group in (area.start / BLOCK * BLOCK..area.end).step_by(GROUP) {
        if !same(group, GROUP)? {
            for at in (group..area.end.min(group + GROUP)).step_by(BLOCK) {
                if same(at, BLOCK)? {
                    continue;
                }
                let end = (at + BLOCK).min(area.end);
                match found.last_mut() {
                    Some(last) if last.end == at => last.end = end,
                    _ => found.push(at..end),
                }
            }
        }
        progress(((group + GROUP).min(area.end) - area.start) as f64 / area.len() as f64);
    }
    Ok(found)
}

/// 키보드의 내용을 `image`와 같게 만든다. 사용자의 사진·GIF(`MEDIA`)는 읽지도 쓰지도 않는다.
///
/// 하나 예외로 `MEDIA`의 끝은 블록 중간이다. 다른 프로그램으로 아주 긴 GIF를 넣어 그 블록의 화면
/// 데이터까지 덮였으면, 블록을 통째로 되돌리면서 GIF의 끝 64KB도 지워진다.
fn update<C: Channel>(isp: &mut Isp<C>, image: &[u8], force: bool, progress: Progress) -> Result<Outcome> {
    // 그림을 먼저 넣어, 새 구성이 아직 비어 있는 자리를 가리키는 일이 없게 한다.
    let mut places = changed(isp, image, PICTURES, &mut |x| progress("바뀐 부분 찾는 중", x * 2.0))?;
    let pictures = places.len();
    let ours = changed(isp, image, 0..OURS, &mut |x| progress("바뀐 부분 찾는 중", 2.0 + x * 18.0))?;
    let next = OURS..OURS + BLOCK;
    let next_crc = crc(&image[next.clone()]);
    // 버튼과 메뉴 그림만 바뀌었으면 나머지는 바로 뒤 블록만 보고 빨리 끝낸다.
    let pictures_only = pictures > 0 && ours.is_empty() && isp.holds(next.clone(), next_crc, &mut |_| {})?;
    if pictures_only {
        progress("나머지 화면 확인 중", 35.0);
    } else {
        // 앞부분(`ours`)의 표가 가리키는 그림을 먼저 넣는다.
        // 글자 그림은 원본에 없던 것이라 처음에는 모두 다르다. 화면이 많이 다른지 셀 때는 뺀다.
        places.extend(changed(isp, image, GLYPHS, &mut |x| progress("나머지 화면 확인 중", 20.0 + x * 3.0))?);
        let mut rest = changed(isp, image, OURS..GLYPHS.start, &mut |x| progress("나머지 화면 확인 중", 23.0 + x))?;
        rest.extend(changed(isp, image, GLYPHS.end..MEDIA.start, &mut |x| progress("나머지 화면 확인 중", 24.0 + x * 5.0))?);
        rest.extend(changed(isp, image, MEDIA.end..PICTURES.start, &mut |x| progress("나머지 화면 확인 중", 29.0 + x * 6.0))?);
        rest.extend(changed(isp, image, PICTURES.end..image.len(), &mut |_| {})?);
        let many = rest.iter().map(Range::len).sum::<usize>() > MANY;
        places.extend(rest);
        places.extend(ours);
        if many && !force {
            return Ok(Outcome::VeryDifferent(places.iter().map(Range::len).sum()));
        }
    }
    if places.is_empty() {
        progress("바뀐 부분 없음", 100.0);
        return Ok(Outcome::AlreadySame);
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
        let mut same = isp.holds(next.clone(), next_crc, &mut |_| {})?;
        for place in places.iter().filter(|p| p.start >= OURS) {
            same &= isp.holds(place.clone(), crc(&image[place.clone()]), &mut |_| {})?;
        }
        same &= isp.holds(0..OURS, crc(&image[..OURS]), &mut |x| progress("넣은 내용 확인 중", 80.0 + x * 20.0))?;
        ensure!(same, "넣은 뒤 다시 확인하니 내용이 다릅니다.");
        Ok(())
    };
    write().context("화면을 바꾸던 중 멈췄습니다. 키보드를 껐다 켜고 화면을 끈 뒤 다시 적용하면 남은 부분을 채웁니다. 그래도 안 되면 업데이터로 복구해 주세요.\n\n원인")?;
    progress("넣은 내용 확인 중", 100.0);
    Ok(Outcome::Written(bytes))
}

/// 화면이 꺼질 때까지 거듭 확인한다. 끄는 동안 연결이 잠깐 끊겨도 기다린다.
fn wait_until_off(patience: Duration, mut ready: impl FnMut() -> Result<bool>, progress: Progress) -> Result<()> {
    let deadline = Instant::now() + patience;
    loop {
        let state = ready();
        if matches!(state, Ok(true)) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            state?;
            bail!("화면이 꺼지지 않아 시작하지 않았습니다. 바뀐 것은 없습니다. USB 모드에서 Fn+스페이스를 5초쯤 눌러 주세요.");
        }
        progress("Fn+스페이스를 5초쯤 눌러 화면을 끄세요. 꺼지면 저절로 시작합니다", 0.0);
        std::thread::sleep(Duration::from_millis(300).min(patience));
    }
}

/// 연결된 키보드를 지금 설정과 같게 만든다. `force`면 많이 달라도 묻지 않고 넣는다.
pub fn apply(root: &Path, settings: &Settings, pictures: &[RgbaImage], force: bool, progress: Progress) -> Result<Outcome> {
    let image = layout::compose(root, settings, pictures)?;
    wait_until_off(PATIENCE, || Ok(Isp(Port::find()?).ready()), progress)?;
    let mut isp = Isp::open(Port::find()?)?;
    update(&mut isp, &image, force, progress)
}

/// 연결된 키보드의 화면이 꺼져 있어 바로 전체를 적용할 수 있는가.
pub fn screen_is_off() -> Result<bool> {
    Ok(Isp(Port::find()?).ready())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::LazyLock;

    const END: usize = PICTURES.end + 5 * PAGE + 4;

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
        let result = update(&mut isp, &IMAGE, false, &mut |_, p| { assert!(p >= last && p <= 100.0, "{last} {p}"); last = p; });
        assert!(last == 100.0 || matches!(result, Err(_) | Ok(Outcome::VeryDifferent(_))));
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
    fn the_rest_of_the_screen_is_filled_in() {
        // 새 키보드처럼 앞뒤가 모두 다르다. 파일의 마지막 조각은 2048바이트보다 짧다.
        let (photo, gif) = (MEDIA.start, MEDIA.end - BLOCK);
        let (result, after) = run(keyboard(&[0, OURS + 3 * BLOCK, GLYPHS.start + 5, photo, gif, END - 1]));
        assert_eq!(result.unwrap(), Outcome::Written(3 * BLOCK + END % BLOCK));
        let left: Vec<_> = (0..END).filter(|i| after.flash[*i] != IMAGE[*i]).collect();
        assert_eq!(left, [photo, gif], "사진과 GIF는 그대로다");
        let pages = after.pages();
        let end = pages.iter().max_by_key(|p| word(p, 1)).unwrap();
        assert_eq!(end.len(), END % PAGE + 12);
        // 그림을 가리키는 표는 앞부분에 있으므로 마지막에 넣는다.
        assert!((word(pages.last().unwrap(), 1) as usize) < BLOCK);
        // 앞부분이 같아도 나머지가 망가졌으면 고친다. 블록 중간에서 끝나는 GIF 자리의 경계도 마찬가지다.
        for at in [OURS, GLYPHS.start - 1, GLYPHS.end - 1, GLYPHS.end, MEDIA.start - 1, MEDIA.end] {
            let (result, after) = run(keyboard(&[at]));
            assert_eq!(result.unwrap(), Outcome::Written(BLOCK), "{at:#x}");
            assert!(after.flash == *IMAGE);
        }
    }

    #[test]
    fn a_very_different_screen_needs_consent() {
        let differs: Vec<_> = (0..=MANY / BLOCK).map(|i| GLYPHS.end + i * BLOCK).collect();
        let (result, after) = run(keyboard(&differs));
        assert!(matches!(result, Ok(Outcome::VeryDifferent(n)) if n == MANY + BLOCK) && after.pages().is_empty());
        let mut isp = Isp::open(after).unwrap();
        assert_eq!(update(&mut isp, &IMAGE, true, &mut |_, _| {}).unwrap(), Outcome::Written(MANY + BLOCK));
        assert!(isp.0.flash == *IMAGE);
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
    fn starts_when_the_screen_turns_off() {
        // 연결 끊김, 켜진 화면(답 없음)을 지나 꺼지면 시작한다.
        struct Silent;
        impl Channel for Silent {
            fn send(&mut self, _: &[u8]) -> Result<()> { Ok(()) }
            fn receive(&mut self, _: &mut [u8]) -> Result<usize> { std::thread::sleep(Duration::from_millis(5)); Ok(0) }
            fn clear(&mut self) -> Result<()> { Ok(()) }
        }
        let (mut tries, mut told) = (0, 0);
        wait_until_off(Duration::from_secs(20), || {
            tries += 1;
            match tries {
                1 => bail!("끊김"),
                2 => Ok(Isp(Silent).ready()),
                _ => Ok(Isp(Keyboard::new(vec![])).ready()),
            }
        }, &mut |_, _| told += 1).unwrap();
        assert_eq!((tries, told), (3, 2));
        assert!(wait_until_off(Duration::ZERO, || Ok(false), &mut |_, _| {}).is_err());
    }

    #[test]
    fn only_the_l99_screen_is_accepted() {
        let open = |controller, flash_ids| Isp::open(Keyboard { controller, flash_ids, ..Keyboard::new(vec![]) }).is_ok();
        assert!(open(CONTROLLERS[0], [FLASH, 0]) && open(CONTROLLERS[1], [0, FLASH]));
        assert!(!open(0x1971_268A, [FLASH, FLASH]) && !open(CONTROLLERS[1], [0xEF4018, 0xEF4018]));
    }
}
