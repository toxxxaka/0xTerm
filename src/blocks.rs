//! OSC 133 boundaries come from the PTY, including replay after reattach.
//! Treat all fields as untrusted display text. Never execute them.
use alacritty_terminal::vte::{Params, Perform};
use std::{collections::VecDeque, sync::Arc};

#[derive(Default, Clone)]
pub struct Block {
    pub command: String,
    pub output: String,
    pub exit: Option<i32>,
    pub elapsed: Option<f64>,
    pub truncated: bool,
    pub done: bool,
    start: Option<f64>,
}
#[derive(Default)]
pub struct History {
    pub items: VecDeque<Arc<Block>>,
    command: Option<String>,
    cr: bool,
}
impl History {
    fn target(&mut self) -> Option<&mut String> {
        if self.command.is_some() {
            return self.command.as_mut();
        }
        self.items
            .front_mut()
            .map(Arc::make_mut)
            .filter(|b| !b.done)
            .map(|b| &mut b.output)
    }
    fn append(&mut self, c: char) {
        if self.command.is_none() && self.items.front().is_none_or(|b| b.done || b.truncated) {
            return;
        }
        let cr = std::mem::take(&mut self.cr);
        let limit = if self.command.is_some() { 4096 } else { 16384 };
        let Some(s) = self.target() else { return };
        if cr && c != '\n' {
            s.truncate(s.rfind('\n').map_or(0, |i| i + 1));
        }
        if s.len() < limit {
            s.push(c)
        } else if let Some(b) = self
            .items
            .front_mut()
            .map(Arc::make_mut)
            .filter(|b| !b.done)
        {
            b.truncated = true
        }
    }
}
// Fish and the line editors repaint the same line several times. Prefer
// the accepted command when a shell supplies the OSC 133 cmdline_url field.
fn decode(raw: &[u8]) -> Option<String> {
    if raw.len() > 12288 {
        return None;
    }
    let mut bytes = Vec::new();
    let mut iter = raw.iter().copied();
    while let Some(c) = iter.next() {
        bytes.push(if c == b'%' {
            let hex = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            hex(iter.next()?)? * 16 + hex(iter.next()?)?
        } else {
            c
        });
    }
    let text = String::from_utf8(bytes).ok()?;
    (text.len() <= 4096
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t')))
    .then_some(text)
}
impl Perform for History {
    fn print(&mut self, c: char) {
        self.append(c)
    }
    fn execute(&mut self, c: u8) {
        match c {
            b'\r' => self.cr = true,
            b'\n' | b'\t' => self.append(c as char),
            8 => {
                if let Some(s) = self.target() {
                    s.pop();
                }
            }
            _ => {}
        }
    }
    fn csi_dispatch(&mut self, _: &Params, _: &[u8], _: bool, c: char) {
        if c == 'K' && self.cr {
            if let Some(s) = self.target() {
                s.truncate(s.rfind('\n').map_or(0, |i| i + 1));
            }
        }
    }
    fn osc_dispatch(&mut self, p: &[&[u8]], _: bool) {
        if p.first() != Some(&b"133".as_slice()) {
            return;
        }
        let number = |i: usize| std::str::from_utf8(p.get(i)?).ok();
        let time = |i| {
            number(i)?
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        self.cr = false;
        match p.get(1).copied() {
            Some(b"A" | b"D") => {
                if p[1] == b"D" {
                    if let Some(b) = self
                        .items
                        .front_mut()
                        .filter(|b| b.done && b.elapsed.is_none())
                    {
                        if let Some((a, z)) = b.start.zip(time(3)) {
                            Arc::make_mut(b).elapsed =
                                Some(z - a).filter(|v| *v >= 0. && v.is_finite());
                        }
                    }
                }
                if let Some(b) = self
                    .items
                    .front_mut()
                    .map(Arc::make_mut)
                    .filter(|b| !b.done)
                {
                    b.done = true;
                    if p[1] == b"D" {
                        b.exit = number(2).and_then(|v| v.parse().ok());
                        b.elapsed = b
                            .start
                            .zip(time(3))
                            .map(|(a, z)| z - a)
                            .filter(|v| *v >= 0. && v.is_finite());
                    }
                }
                self.command = None;
            }
            Some(b"B") => self.command = Some(String::new()),
            Some(b"C") => {
                let encoded = p.iter().find_map(|s| s.strip_prefix(b"cmdline_url="));
                let echoed = self.command.take();
                let Some(command) = encoded.map(decode).unwrap_or(echoed) else {
                    return;
                };
                let command = command.trim();
                if command.is_empty() {
                    return;
                }
                // Fish 4 may send its own C/D immediately before our hooks.
                if let Some(last) = self
                    .items
                    .front_mut()
                    .filter(|b| !b.done && b.command == command && b.output.is_empty())
                {
                    Arc::make_mut(last).start = time(2);
                    return;
                }
                self.items.truncate(79);
                self.items.push_front(Arc::new(Block {
                    command: command.to_owned(),
                    start: time(2),
                    ..Block::default()
                }));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_ansi() {
        let mut h = History::default();
        let mut parser = alacritty_terminal::vte::Parser::new();
        for byte in "\x1b]133;B\x07echo мир\r\n\x1b]133;C;10\x07\x1b[31mмир\x1b[0m\r\n\x1b]133;D;2;11.5\x1b\\".as_bytes(){
            parser.advance(&mut h,&[*byte]);
        }
        let b = &h.items[0];
        assert_eq!(b.command, "echo мир");
        assert_eq!(b.output, "мир\n");
        assert_eq!(b.exit, Some(2));
        assert_eq!(b.elapsed, Some(1.5));
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;
    #[test]
    fn editor_redraw_and_fish_duplicate_markers() {
        let mut h = History::default();
        let mut parser = alacritty_terminal::vte::Parser::new();
        parser.advance(&mut h,b"\x1b]133;B\x07eecech\x1b]133;C;cmdline_url=echo%20hello\x07\x1b]133;C;10;cmdline_url=echo%20hello\x07hello\r\n\x1b]133;D;0\x07\x1b]133;D;0;11\x07");
        assert_eq!(h.items.len(), 1);
        assert_eq!(h.items[0].command, "echo hello");
        assert_eq!(h.items[0].elapsed, Some(1.));
        assert_eq!(decode(b"%1B%5B2J"), None);
        assert_eq!(decode(b"%D1%8F%3B").unwrap(), "я;");
    }
    #[test]
    fn powershell_command_replaces_echo() {
        let mut h = History::default();
        alacritty_terminal::vte::Parser::new().advance(&mut h,b"\x1b]133;B\x07eecech\x1b]133;C;10;cmdline_url=%2Fbin%2Ffalse\x07\x1b]133;D;1;10.5\x07");
        assert_eq!(h.items[0].command, "/bin/false");
        assert_eq!(h.items[0].exit, Some(1));
    }
}
