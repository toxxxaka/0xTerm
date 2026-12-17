use crate::{render::TerminalView, terminal::TerminalBackend};
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use egui::{Event, Modifiers, PointerButton, Response};
use std::time::Duration;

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
        // Drag-selection auto-scroll: holding the primary button near/above the
        // top edge or near/below the bottom edge continuously scrolls scrollback
        // and extends the selection to the revealed edge row.
        let (pointer, primary_down) = response.ctx.input(|i| {
            (
                i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()),
                i.pointer.primary_down(),
            )
        });
        if self.selecting && !primary_down {
            self.selecting = false;
        }
        if self.selecting && primary_down {
            if let Some(pos) = pointer {
                let top = view.origin.y;
                let bottom = top + view.rows as f32 * view.row_height;
                let threshold = (view.row_height * 1.5).max(18.0);
                let lines = edge_scroll_lines(pos.y, view.origin.y, view.rows, view.row_height);
                let edge_row = if pos.y < top + threshold {
                    Some(0usize)
                } else if pos.y > bottom - threshold {
                    Some(view.rows.saturating_sub(1))
                } else {
                    None
                };
                if lines != 0 {
                    backend.scroll(lines);
                }
                if let Some(row) = edge_row {
                    let x = ((pos.x - view.origin.x) / view.cell_width)
                        .clamp(0., view.columns as f32 - 0.001);
                    let cell = Point::new(row, Column(x as usize));
                    let side = if x.fract() < 0.5 {
                        Side::Left
                    } else {
                        Side::Right
                    };
                    backend.select(cell, side, None);
                    response
                        .ctx
                        .request_repaint_after(Duration::from_millis(30));
                }
            }
        }
        Ok(())
    }
}

/// Pure helper used by tests and mouse auto-scroll: positive = scroll toward
/// older scrollback (top edge), negative = toward live output (bottom edge).
pub(crate) fn edge_scroll_lines(
    pointer_y: f32,
    origin_y: f32,
    rows: usize,
    row_height: f32,
) -> i32 {
    let top = origin_y;
    let bottom = top + rows as f32 * row_height;
    let threshold = (row_height * 1.5).max(18.0);
    if pointer_y < top + threshold {
        let depth = ((top + threshold - pointer_y) / threshold).clamp(0.25, 2.0);
        (depth * 3.0).ceil().max(1.0) as i32
    } else if pointer_y > bottom - threshold {
        let depth = ((pointer_y - (bottom - threshold)) / threshold).clamp(0.25, 2.0);
        -((depth * 3.0).ceil().max(1.0) as i32)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_scroll_direction_and_thresholds() {
        // 24-row view starting at y=100 with 18px rows => top zone <127, bottom zone >532.5
        assert_eq!(super::edge_scroll_lines(126., 100., 24, 18.), 1);
        assert!(super::edge_scroll_lines(90., 100., 24, 18.) > 1);
        assert_eq!(super::edge_scroll_lines(200., 100., 24, 18.), 0);
        assert!(super::edge_scroll_lines(520., 100., 24, 18.) < -1);
        assert_eq!(super::edge_scroll_lines(600., 100., 24, 18.), -6);
    }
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
