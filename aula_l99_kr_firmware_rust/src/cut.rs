//! 그림에서 키보드 화면에 쓸 부분. 비율은 늘 키보드 화면(320×480)과 같다.
use crate::media::{HEIGHT, WIDTH};

/// 원래 그림의 화소 단위.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: f64, pub y: f64, pub w: f64 }

/// 쓸 부분과 구간. 정하지 않으면 가운데와 전체.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cut {
    pub area: Option<Area>,
    /// 시작과 끝(ms).
    pub range: Option<(u32, u32)>,
}

const TALL: f64 = HEIGHT as f64 / WIDTH as f64;
/// 이보다 작게 자르면 화면에서 너무 흐려진다.
const SMALLEST: f64 = 40.0;

impl Area {
    pub fn h(&self) -> f64 {
        self.w * TALL
    }
    fn widest((w, h): (u32, u32)) -> f64 {
        (w as f64).min(h as f64 / TALL)
    }
    /// 가운데에 들어가는 가장 큰 영역.
    pub fn largest(size: (u32, u32)) -> Self {
        let w = Self::widest(size);
        Self { x: (size.0 as f64 - w) / 2.0, y: (size.1 as f64 - w * TALL) / 2.0, w }
    }
    /// 그림 안에 있도록 크기와 자리를 고친다.
    pub fn inside(self, size: (u32, u32)) -> Self {
        let widest = Self::widest(size);
        let w = self.w.clamp(SMALLEST.min(widest), widest);
        let within = |v: f64, room: f64| v.min(room).max(0.0);
        Self { x: within(self.x, size.0 as f64 - w), y: within(self.y, size.1 as f64 - w * TALL), w }
    }
    pub fn moved(self, dx: f64, dy: f64, size: (u32, u32)) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..self }.inside(size)
    }
    /// 가운데를 유지하며 크기를 바꾼다.
    pub fn scaled(self, by: f64, size: (u32, u32)) -> Self {
        let widest = Self::widest(size);
        let w = (self.w * by).clamp(SMALLEST.min(widest), widest);
        Self { x: self.x + (self.w - w) / 2.0, y: self.y + (self.w - w) * TALL / 2.0, w }.inside(size)
    }
    /// 한 모서리를 (px, py)로 끈다. 맞은편 모서리는 움직이지 않는다.
    pub fn resized(self, (right, bottom): (bool, bool), px: f64, py: f64, size: (u32, u32)) -> Self {
        let (ax, ay) = (if right { self.x } else { self.x + self.w }, if bottom { self.y } else { self.y + self.h() });
        let reach = |to: f64, from: f64, forward: bool| if forward { to - from } else { from - to };
        let room = (if right { size.0 as f64 - ax } else { ax }).min(if bottom { size.1 as f64 - ay } else { ay } / TALL);
        let w = reach(px, ax, right).max(reach(py, ay, bottom) / TALL).max(SMALLEST).min(room);
        Self { x: if right { ax } else { ax - w }, y: if bottom { ay } else { ay - w * TALL }, w }
    }
    /// 잘라 낼 화소 범위(x, y, 너비, 높이).
    pub fn pixels(self, size: (u32, u32)) -> (u32, u32, u32, u32) {
        let a = self.inside(size);
        let (x, y) = (a.x.round() as u32, a.y.round() as u32);
        (x, y, (a.w.round() as u32).clamp(1, size.0 - x), (a.h().round() as u32).clamp(1, size.1 - y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_inside_and_keeps_its_shape() {
        for size in [(322, 915), (1920, 1080), (30, 20), (1080, 1920)] {
            let whole = Area::largest(size);
            let ok = |a: Area| a.x >= -1e-6 && a.y >= -1e-6 && a.x + a.w <= size.0 as f64 + 1e-6 && a.y + a.h() <= size.1 as f64 + 1e-6 && a.w > 0.0;
            assert!(ok(whole));
            for a in [whole, whole.scaled(0.5, size), whole.scaled(0.01, size), whole.moved(-9e9, 9e9, size)] {
                for (px, py) in [(-500.0, -500.0), (10.0, 10.0), (9e9, 9e9), (100.0, 900.0)] {
                    for corner in [(false, false), (true, false), (false, true), (true, true)] {
                        assert!(ok(a.resized(corner, px, py, size)), "{size:?} {a:?} {corner:?}");
                    }
                    assert!(ok(a.moved(px, py, size)) && ok(a.scaled(9e9, size)));
                }
                let (x, y, w, h) = a.pixels(size);
                assert!(w > 0 && h > 0 && x + w <= size.0 && y + h <= size.1);
            }
        }
    }

    #[test]
    fn dragging_a_corner_keeps_the_opposite_one() {
        let size = (1000, 1000);
        let a = Area { x: 200.0, y: 200.0, w: 200.0 };
        assert_eq!(a.resized((true, true), 500.0, 0.0, size), Area { w: 300.0, ..a });
        assert_eq!(a.resized((false, false), 100.0, 500.0, size), Area { x: 100.0, y: 50.0, w: 300.0 });
    }
}
