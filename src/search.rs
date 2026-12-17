use crate::terminal::TerminalBackend;
use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Direction, Point},
    term::search::{RegexIter, RegexSearch},
};
use std::{
    ops::RangeInclusive,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Search {
    pub open: bool,
    pub focus: bool,
    query: String,
    case: bool,
    regex: bool,
    invalid: bool,
    matches: Vec<RangeInclusive<Point>>,
    current: usize,
    revision: u64,
    scanned: Option<Instant>,
}
impl Search {
    pub fn hit(&self, p: Point) -> Option<bool> {
        if !self.open {
            return None;
        }
        let i = self.matches.partition_point(|m| *m.end() < p);
        self.matches
            .get(i)
            .filter(|m| m.contains(&p))
            .map(|_| i == self.current)
    }
    fn update(&mut self, backend: &TerminalBackend, changed: bool, step: isize) {
        let rev = backend.revision.load(Ordering::Acquire);
        let refresh = changed || self.scanned.is_none() || rev != self.revision;
        if refresh {
            self.scanned = Some(Instant::now());
            self.revision = rev;
            self.matches.clear();
            self.invalid = false;
            if self.query.is_empty() {
                return;
            }
            let mut pattern = String::new();
            for c in self.query.chars() {
                if !self.regex && r"\.^$|?*+()[]{}".contains(c) {
                    pattern.push('\\')
                }
                pattern.push(c)
            }
            let flag = if self.case { "-i" } else { "i" };
            let Ok(mut regex) = RegexSearch::new(&format!("(?{flag}:{pattern})")) else {
                self.invalid = true;
                return;
            };
            backend.with_term(|t| {
                let a = Point::new(t.topmost_line(), Column(0));
                let b = Point::new(t.bottommost_line(), t.last_column());
                self.matches
                    .extend(RegexIter::new(a, b, Direction::Right, t, &mut regex));
            });
            if changed || self.current >= self.matches.len() {
                self.current = self.matches.len().saturating_sub(1)
            }
        }
        if !self.matches.is_empty() && (changed || step != 0) {
            self.current =
                (self.current as isize + step).rem_euclid(self.matches.len() as isize) as usize;
            backend.with_term(|t| t.scroll_to_point(*self.matches[self.current].start()));
        }
        if refresh || step != 0 {
            backend.touch_view();
        }
    }
    pub fn bar(&mut self, ui: &mut egui::Ui, backend: &TerminalBackend, enabled: bool) {
        use egui::Key;
        let mut step = 0;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            ui.spacing_mut().button_padding.x = 4.;
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Поиск по выводу")
                    .desired_width((ui.available_width() - 228.).clamp(50., 430.))
                    .char_limit(512),
            );
            let (enter, shift, escape) = ui.input(|i| {
                (
                    i.key_pressed(Key::Enter),
                    i.modifiers.shift,
                    i.key_pressed(Key::Escape),
                )
            });
            if enabled && !escape && (self.focus || enter || !field.has_focus()) {
                field.request_focus();
                self.focus = false;
            }
            if enabled && enter {
                step = if shift { -1 } else { 1 }
            }
            let case = ui
                .toggle_value(&mut self.case, "Aa")
                .on_hover_text("Учитывать регистр");
            let regex = ui
                .toggle_value(&mut self.regex, ".*")
                .on_hover_text("Регулярное выражение");
            if ui
                .button("↑")
                .on_hover_text("Назад · Shift+Enter")
                .clicked()
            {
                step = -1
            }
            if ui.button("↓").on_hover_text("Вперёд · Enter").clicked() {
                step = 1
            }
            if ui.button("×").on_hover_text("Закрыть · Esc").clicked() || (enabled && escape)
            {
                self.open = false;
                field.surrender_focus();
            }
            let changed = field.changed() || case.changed() || regex.changed();
            if changed
                || step != 0
                || self
                    .scanned
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(180))
            {
                self.update(backend, changed, step)
            } else if self.revision != backend.revision.load(Ordering::Acquire) {
                ui.ctx().request_repaint_after(Duration::from_millis(180))
            }
            if self.invalid {
                ui.colored_label(egui::Color32::LIGHT_RED, "Ошибка");
            } else if !self.query.is_empty() {
                ui.label(format!(
                    "{} / {}",
                    if self.matches.is_empty() {
                        0
                    } else {
                        self.current + 1
                    },
                    self.matches.len()
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_unicode_wrap_and_navigation() {
        use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
        let (backend, _) = TerminalBackend::disconnected(
            crate::terminal::TerminalSize::new(8, 3),
            &egui::Context::default(),
        );
        let mut parser = Processor::<StdSyncHandler>::new();
        backend.with_term(|t| {
            parser.advance(t, "123456МИР.\r\nстрока\r\nещё\r\nмир.\r\nмир?".as_bytes())
        });
        let mut s = Search {
            query: "мир.".into(),
            open: true,
            ..Default::default()
        };
        s.update(&backend, true, 0);
        assert_eq!(s.matches.len(), 2);
        s.update(&backend, false, 1);
        assert_eq!(s.current, 0);
        assert!(backend.with_term(|t| t.grid().display_offset() > 0));
        assert_eq!(s.hit(*s.matches[0].end()), Some(true));
        s.case = true;
        s.update(&backend, true, 0);
        assert_eq!(s.matches.len(), 1);
        s.regex = true;
        s.update(&backend, true, 0);
        assert_eq!(s.matches.len(), 2);
        s.query = "[".into();
        s.update(&backend, true, 0);
        assert!(s.invalid && s.matches.is_empty());
    }
}
