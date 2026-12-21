use super::{CellPoint, Scroll, Session, TermMode};
use gpui::{Pixels, Point, ScrollWheelEvent, px};

#[derive(Default)]
pub(super) struct Mouse {
    pub down: bool,
    pub last: Option<CellPoint>,
    remainder: f32,
}

fn encode(mode: TermMode, code: u8, x: usize, y: usize, release: bool) -> Vec<u8> {
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if release { 'm' } else { 'M' };
        return format!("\x1b[<{code};{x};{y}{suffix}").into_bytes();
    }
    let mut data = vec![27, b'[', b'M', 32 + if release { 3 } else { code }];
    for n in [x, y] {
        if mode.contains(TermMode::UTF8_MOUSE) {
            let ch = char::from_u32((32 + n.min(2015)) as u32).unwrap();
            data.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            data.push(32 + n.min(223) as u8);
        }
    }
    data
}
impl Session {
    pub fn page(&mut self, up: bool) {
        if self
            .term
            .mode()
            .intersects(TermMode::ALT_SCREEN | TermMode::MOUSE_MODE)
        {
            let _ = self
                .tx
                .send(if up { b"\x1b[5~" } else { b"\x1b[6~" }.to_vec());
        } else {
            self.links.dirty = true;
            self.term
                .scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
        }
    }
    pub(super) fn mouse_mode(&self) -> bool {
        self.term.mode().intersects(TermMode::MOUSE_MODE) && self.term.grid().display_offset() == 0
    }
    pub(super) fn report(&mut self, code: u8, pos: Point<Pixels>, release: bool) {
        if !self.term.mode().intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let p = self.cell(pos);
        self.mouse.last = Some(p);
        let data = encode(
            *self.term.mode(),
            code,
            p.column.0 + 1,
            (p.line.0 + self.term.grid().display_offset() as i32) as usize + 1,
            release,
        );
        let _ = self.tx.send(data);
    }
    pub(super) fn wheel(&mut self, e: &ScrollWheelEvent) {
        let dy = f32::from(e.delta.pixel_delta(px(self.metrics.height)).y) / self.metrics.height;
        self.mouse.remainder += dy;
        let steps = self.mouse.remainder.trunc() as i32;
        if steps == 0 {
            return;
        }
        self.mouse.remainder -= steps as f32;
        self.press = None;
        if !e.modifiers.shift && self.mouse_mode() {
            for _ in 0..steps.unsigned_abs().min(20) {
                self.report(if steps > 0 { 64 } else { 65 }, e.position, false);
            }
        } else if !e.modifiers.shift && self.term.mode().contains(TermMode::ALT_SCREEN) {
            let page = if steps > 0 { b"\x1b[5~" } else { b"\x1b[6~" };
            let _ = self.tx.send(page.to_vec());
        } else {
            self.links.dirty = true;
            self.term.scroll_display(Scroll::Delta(steps));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{TermMode, encode};
    #[test]
    fn mouse_events() {
        let mode = TermMode::SGR_MOUSE;
        assert_eq!(encode(mode, 64, 9, 3, false), b"\x1b[<64;9;3M");
        assert_eq!(encode(mode, 65, 9, 3, false), b"\x1b[<65;9;3M");
        assert_eq!(encode(mode, 0, 9, 3, false), b"\x1b[<0;9;3M");
        assert_eq!(encode(mode, 0, 9, 3, true), b"\x1b[<0;9;3m");
        assert_eq!(encode(TermMode::empty(), 0, 1, 1, true), b"\x1b[M#!!");
    }
}
