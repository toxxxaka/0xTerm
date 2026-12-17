use crate::{render::TerminalView, terminal::TerminalBackend};
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use egui::{Event, Modifiers, PointerButton, Response};

#[derive(Default)]
pub struct Mouse {
    selecting: bool,
    pressed: Option<u8>,
    last: Option<Point<usize>>,
    scroll: f32,
}

fn report(mode: TermMode, cell: Point<usize>, code: u8, release: bool, mods: Modifiers) -> Vec<u8> {
    let flags = 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
    let x = cell.column.0 + 1;
    let y = cell.line + 1;
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if release { 'm' } else { 'M' };
        return format!("\x1b[<{};{x};{y}{suffix}", code + flags).into_bytes();
    }
    let utf8 = mode.contains(TermMode::UTF8_MOUSE);
    if x.max(y) > if utf8 { 2015 } else { 223 } {
        return vec![];
    }
    let button = if release { 3 } else { code };
    let mut out = vec![27, b'[', b'M', 32 + button + flags];
    for n in [x, y] {
        if utf8 {
            out.extend_from_slice(
                char::from_u32(n as u32 + 32)
                    .unwrap()
                    .encode_utf8(&mut [0; 4])
                    .as_bytes(),
            );
        } else {
            out.push(n as u8 + 32);
        }
    }
    out
}

impl Mouse {
    pub fn handle(
        &mut self,
        response: &Response,
        view: &TerminalView,
        backend: &mut TerminalBackend,
    ) -> std::io::Result<()> {
        let mode = backend.mode();
        let tracking = mode.intersects(TermMode::MOUSE_MODE);
        let hit = |pos: egui::Pos2| {
            let offset = pos - view.origin;
            let x = (offset.x / view.cell_width).clamp(0., view.columns as f32 - 0.001);
            let y = (offset.y / view.row_height) as usize;
            (
                Point::new(y.min(view.rows - 1), Column(x as usize)),
                if x.fract() < 0.5 {
                    Side::Left
                } else {
                    Side::Right
                },
            )
        };
        let (events, mods, hover, delta) = response.ctx.input(|i| {
            (
                i.events.clone(),
                i.modifiers,
                i.pointer.hover_pos(),
                i.smooth_scroll_delta.y,
            )
        });
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => {
                    let code = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Middle => 1,
                        PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    let (cell, side) = hit(pos);
                    if pressed {
                        if !response.rect.contains(pos) {
                            continue;
                        }
                        if tracking && !modifiers.shift {
                            self.pressed = Some(code);
                            self.last = Some(cell);
                            backend.write(&report(mode, cell, code, false, modifiers))?;
                        } else if code == 0 {
                            self.selecting = true;
                            backend.select(cell, side, Some(SelectionType::Simple));
                        }
                    } else if self.pressed == Some(code) {
                        self.pressed = None;
                        if tracking {
                            backend.write(&report(mode, cell, code, true, modifiers))?;
                        }
                    } else if code == 0 && self.selecting {
                        self.selecting = false;
                        let kind = if response.triple_clicked() {
                            Some(SelectionType::Lines)
                        } else if response.double_clicked() {
                            Some(SelectionType::Semantic)
                        } else {
                            None
                        };
                        backend.select(cell, side, kind);
                    }
                }
                Event::PointerMoved(pos) => {
                    let (cell, side) = hit(pos);
                    if self.selecting {
                        backend.select(cell, side, None);
                    } else if response.rect.contains(pos)
                        && !mods.shift
                        && self.last != Some(cell)
                        && (mode.contains(TermMode::MOUSE_MOTION)
                            || (self.pressed.is_some() && mode.contains(TermMode::MOUSE_DRAG)))
                    {
                        self.last = Some(cell);
                        backend.write(&report(
                            mode,
                            cell,
                            32 + self.pressed.unwrap_or(3),
                            false,
                            mods,
                        ))?;
                    }
                }
                Event::WindowFocused(false) => *self = Self::default(),
                _ => {}
            }
        }
        if let Some(pos) = hover.filter(|p| response.rect.contains(*p) && delta != 0.) {
            self.scroll += delta / view.row_height;
            let lines = self.scroll.trunc() as i32;
            self.scroll = self.scroll.fract();
            if tracking && !mods.shift {
                let bytes = report(
                    mode,
                    hit(pos).0,
                    if lines > 0 { 64 } else { 65 },
                    false,
                    mods,
                );
                for _ in 0..lines.unsigned_abs().min(64) {
                    backend.write(&bytes)?;
                }
            } else if lines != 0 {
                backend.scroll(lines);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_coordinates_and_release() {
        let p = Point::new(4, Column(7));
        assert_eq!(
            report(TermMode::SGR_MOUSE, p, 0, false, Modifiers::CTRL),
            b"\x1b[<16;8;5M"
        );
        assert_eq!(
            report(TermMode::SGR_MOUSE, p, 2, true, Modifiers::NONE),
            b"\x1b[<2;8;5m"
        );
        assert_eq!(
            report(TermMode::empty(), p, 0, true, Modifiers::NONE),
            b"\x1b[M#(%"
        );
        assert!(report(
            TermMode::empty(),
            Point::new(0, Column(223)),
            0,
            false,
            Modifiers::NONE
        )
        .is_empty());
    }
}
