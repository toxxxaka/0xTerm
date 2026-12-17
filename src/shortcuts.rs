use crate::workspace::{Action, COMMANDS};
use egui::{Key, Modifiers, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Bindings(BTreeMap<String, String>);

fn chord(key: Key, m: Modifiers) -> String {
    let key = match key {
        Key::PageDown => "PgDn",
        Key::PageUp => "PgUp",
        Key::Comma => ",",
        k => k.name(),
    };
    format!(
        "{}{}{}{}",
        if m.ctrl { "Ctrl+" } else { "" },
        if m.alt { "Alt+" } else { "" },
        if m.shift { "Shift+" } else { "" },
        key
    )
}
impl Bindings {
    pub fn label(&self, a: Action) -> &str {
        self.0
            .get(&format!("{a:?}"))
            .map(String::as_str)
            .unwrap_or_else(|| COMMANDS.iter().find(|c| c.0 == a).unwrap().2)
    }
    pub fn lookup(&self, key: Key, m: Modifiers) -> Option<Action> {
        if (!m.ctrl && !m.alt) || m.mac_cmd {
            return None;
        }
        let s = chord(key, m);
        COMMANDS.iter().find(|c| self.label(c.0) == s).map(|c| c.0)
    }
    fn assign(&mut self, a: Action, s: &str) -> Result<(), String> {
        if !s.is_empty() {
            if let Some(other) = COMMANDS.iter().find(|c| c.0 != a && self.label(c.0) == s) {
                return Err(format!("{s} уже используется для «{}»", other.1));
            }
        }
        self.0.insert(format!("{a:?}"), s.to_owned());
        Ok(())
    }
    pub fn publish(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("bindings"),
                std::sync::Arc::new(self.clone()),
            )
        });
    }
    pub fn editor(&mut self, ui: &mut Ui, capture: &mut Option<Action>, error: &mut String) {
        ui.small("Нажмите на сочетание и введите новое с Ctrl или Alt. Esc отменяет запись.");
        if let Some(a) = *capture {
            let event = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = event {
                if key == Key::Escape {
                    ui.input_mut(|i| {
                        i.consume_key(Modifiers::NONE, Key::Escape);
                    });
                    *capture = None;
                    error.clear();
                } else if (!m.ctrl && !m.alt)
                    || m.mac_cmd
                    || (m.ctrl
                        && !m.alt
                        && ((!m.shift && matches!(key, Key::C | Key::V | Key::X | Key::Num0))
                            || (m.shift && matches!(key, Key::Equals | Key::Plus | Key::Minus))))
                {
                    *error="Выберите сочетание с Ctrl или Alt, свободное от прерывания, буфера обмена и масштаба".into();
                } else {
                    match self.assign(a, &chord(key, m)) {
                        Ok(()) => {
                            *capture = None;
                            error.clear();
                        }
                        Err(e) => *error = e,
                    }
                }
            }
        }
        egui::Grid::new("bindings-grid")
            .striped(true)
            .show(ui, |ui| {
                for &(a, title, default, _) in COMMANDS {
                    ui.label(title);
                    let label = if *capture == Some(a) {
                        "Нажмите клавиши…"
                    } else if self.label(a).is_empty() {
                        "Назначить"
                    } else {
                        self.label(a)
                    };
                    if ui.button(label).clicked() {
                        *capture = Some(a);
                        error.clear();
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Снять назначение")
                        .clicked()
                    {
                        *capture = None;
                        error.clear();
                        let _ = self.assign(a, "");
                    }
                    if ui.small_button("Сброс").on_hover_text(default).clicked() {
                        *capture = None;
                        *error = self.assign(a, default).err().unwrap_or_default();
                    }
                    ui.end_row();
                }
            });
    }
}
pub fn hint(ui: &Ui, a: Action) -> String {
    ui.ctx()
        .data(|d| d.get_temp::<std::sync::Arc<Bindings>>(egui::Id::unique("bindings")))
        .unwrap_or_default()
        .label(a)
        .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rebind_roundtrip() {
        let mut b = Bindings::default();
        for &(a, _, _, key) in COMMANDS {
            let mut m = Modifiers::CTRL;
            m.shift = !matches!(a, Action::Settings | Action::Prev | Action::Next);
            assert_eq!(b.lookup(key, m), Some(a));
        }
        assert!(b.assign(Action::New, "Ctrl+Shift+F").is_err());
        b.assign(Action::New, "Alt+T").unwrap();
        let b: Bindings = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(b.lookup(Key::T, Modifiers::ALT), Some(Action::New));
        assert_eq!(b.lookup(Key::T, Modifiers::CTRL | Modifiers::SHIFT), None);
    }
}
