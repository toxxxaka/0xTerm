use crate::workspace::{Action, COMMANDS};
use egui::{Key, Modifiers, Ui};
use serde::{de::Visitor, ser::SerializeMap, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct Bindings(BTreeMap<String, Vec<String>>);

impl Serialize for Bindings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}
impl<'de> Deserialize<'de> for Bindings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Bindings;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("shortcut bindings map")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Bindings, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = map.next_entry::<String, OneOrMany>()? {
                    let list = match v {
                        OneOrMany::One(s) => {
                            if s.is_empty() {
                                vec![]
                            } else {
                                vec![s]
                            }
                        }
                        OneOrMany::Many(v) => v.into_iter().filter(|s| !s.is_empty()).collect(),
                    };
                    out.insert(k, list);
                }
                Ok(Bindings(out))
            }
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum OneOrMany {
            One(String),
            Many(Vec<String>),
        }
        deserializer.deserialize_map(V)
    }
}

/// Mouse/window systems report modifier keys themselves as Key events. They
/// must never terminate shortcut capture; wait for the actual non-modifier key.
fn is_modifier_key(key: Key) -> bool {
    matches!(
        key,
        Key::AltLeft
            | Key::AltRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::ShiftLeft
            | Key::ShiftRight
            | Key::SuperLeft
            | Key::SuperRight
            | Key::CapsLock
            | Key::NumLock
            | Key::ScrollLock
            | Key::Copy
            | Key::Cut
            | Key::Paste
    )
}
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
fn default_value(a: Action) -> &'static str {
    COMMANDS.iter().find(|c| c.0 == a).unwrap().2
}
pub fn defaults(a: Action) -> Vec<String> {
    let mut v = vec![default_value(a).to_owned()];
    // Preserve Ctrl+PageUp/PageDown as secondary tab navigation bindings.
    match a {
        Action::Next => v.push("Ctrl+PgDn".into()),
        Action::Prev => v.push("Ctrl+PgUp".into()),
        _ => {}
    }
    v
}
impl Bindings {
    pub fn labels(&self, a: Action) -> Vec<String> {
        self.0
            .get(&format!("{a:?}"))
            .cloned()
            .unwrap_or_else(|| defaults(a))
    }
    pub fn label(&self, a: Action) -> &str {
        self.0
            .get(&format!("{a:?}"))
            .and_then(|v| v.first())
            .map(String::as_str)
            .unwrap_or_else(|| default_value(a))
    }
    pub fn lookup(&self, key: Key, m: Modifiers) -> Option<Action> {
        if (!m.ctrl && !m.alt) || m.mac_cmd {
            return None;
        }
        let s = chord(key, m);
        COMMANDS
            .iter()
            .find(|c| self.labels(c.0).iter().any(|l| l == &s))
            .map(|c| c.0)
    }
    fn conflict(&self, a: Action, s: &str) -> Option<Action> {
        if s.is_empty() {
            return None;
        }
        COMMANDS
            .iter()
            .find(|c| c.0 != a && self.labels(c.0).iter().any(|l| l == s))
            .map(|c| c.0)
    }
    pub fn add(&mut self, a: Action, s: &str) -> Result<(), String> {
        if let Some(other) = self.conflict(a, s) {
            return Err(format!("{s} already assigned to {}", other_title(other)));
        }
        let mut list = self.labels(a);
        if !list.iter().any(|l| l == s) {
            list.push(s.to_owned());
        }
        self.0.insert(format!("{a:?}"), list);
        Ok(())
    }
    pub fn remove(&mut self, a: Action, s: &str) {
        let mut list = self.labels(a);
        list.retain(|l| l != s);
        self.0.insert(format!("{a:?}"), list);
    }
    pub fn reset(&mut self, a: Action) {
        self.0.remove(&format!("{a:?}"));
    }
    pub fn restore_all(&mut self) {
        self.0.clear();
    }
    pub fn export_json(&self) -> String {
        serde_json::to_string_pretty(&self.0).unwrap_or_else(|_| "{}".into())
    }
    #[allow(dead_code)]
    pub fn import_json(text: &str) -> Result<Self, String> {
        let mut b: Bindings = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for &(a, _, _, _) in COMMANDS {
            for s in b.labels(a) {
                if let Some(other) = b.conflict(a, &s) {
                    return Err(format!("{s} conflicts with {}", other_title(other)));
                }
            }
        }
        b.0.retain(|_, v| !v.is_empty());
        Ok(b)
    }
    pub fn publish(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("bindings"),
                std::sync::Arc::new(self.clone()),
            )
        });
    }
    pub fn editor(
        &mut self,
        ui: &mut Ui,
        capture: &mut Option<Action>,
        error: &mut String,
        search: &mut String,
        import_text: &mut String,
    ) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text("Search actions…")
                    .desired_width(260.),
            );
            if ui.button("Restore defaults").clicked() {
                self.restore_all();
                *error = String::new();
            }
            if ui.button("Copy JSON").clicked() {
                ui.ctx().copy_text(self.export_json());
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(import_text)
                    .hint_text("Paste exported shortcut JSON to import")
                    .desired_width(280.),
            );
            if ui.button("Import JSON").clicked() {
                match Self::import_json(import_text) {
                    Ok(imported) => {
                        *self = imported;
                        *error = String::new();
                    }
                    Err(e) => *error = e,
                }
            }
        });
        ui.small("Click a binding and press the full chord (for example Alt+Right or Ctrl+Alt+K); modifier keys alone are ignored until the final key is pressed. Esc cancels capture. Multiple bindings per action are supported; conflicts are rejected.");
        if let Some(a) = *capture {
            let event = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } if !is_modifier_key(*key) => Some((*key, *modifiers)),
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
                    *error =
                        "Choose Ctrl/Alt chord not conflicting with interrupt, clipboard or zoom"
                            .into();
                } else {
                    match self.add(a, &chord(key, m)) {
                        Ok(()) => {
                            *capture = None;
                            error.clear();
                        }
                        Err(e) => *error = e,
                    }
                }
            }
        }
        egui::ScrollArea::vertical()
            .max_height(280.)
            .show(ui, |ui| {
                egui::Grid::new("bindings-grid")
                    .striped(true)
                    .show(ui, |ui| {
                        let q = search.trim().to_lowercase();
                        for &(a, title, _, _) in COMMANDS {
                            let labels = self.labels(a);
                            if !q.is_empty()
                                && !title.to_lowercase().contains(&q)
                                && !labels.iter().any(|l| l.to_lowercase().contains(&q))
                            {
                                continue;
                            }
                            ui.label(title);
                            ui.horizontal_wrapped(|ui| {
                                let labels_now = self.labels(a);
                                for l in &labels_now {
                                    let text = if *capture == Some(a) {
                                        "Press keys…".to_owned()
                                    } else {
                                        l.clone()
                                    };
                                    if ui
                                        .button(text)
                                        .on_hover_text("Click to add another binding")
                                        .clicked()
                                    {
                                        *capture = Some(a);
                                        error.clear();
                                    }
                                    if ui
                                        .small_button("×")
                                        .on_hover_text("Remove binding")
                                        .clicked()
                                    {
                                        *capture = None;
                                        error.clear();
                                        self.remove(a, l);
                                    }
                                }
                            });
                            if ui.small_button("Reset").clicked() {
                                *capture = None;
                                error.clear();
                                self.reset(a);
                            }
                            ui.end_row();
                        }
                    });
            });
    }
}
fn other_title(a: Action) -> &'static str {
    COMMANDS
        .iter()
        .find(|c| c.0 == a)
        .map(|c| c.1)
        .unwrap_or("another action")
}
pub fn hint(ui: &Ui, a: Action) -> String {
    ui.ctx()
        .data(|d| d.get_temp::<std::sync::Arc<Bindings>>(egui::Id::unique("bindings")))
        .unwrap_or_default()
        .labels(a)
        .into_iter()
        .next()
        .unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modifier_keys_never_complete_capture_and_defaults_are_unique() {
        for key in [
            Key::AltLeft,
            Key::AltRight,
            Key::ControlLeft,
            Key::ControlRight,
            Key::ShiftLeft,
            Key::ShiftRight,
            Key::SuperLeft,
            Key::SuperRight,
        ] {
            assert!(is_modifier_key(key));
        }
        assert!(!is_modifier_key(Key::ArrowRight));
        assert!(!is_modifier_key(Key::K));
        let b = Bindings::default();
        let mut seen = std::collections::HashSet::new();
        for &(a, _, _, _) in COMMANDS {
            for label in b.labels(a) {
                assert!(
                    seen.insert(label.clone()),
                    "duplicate default binding {label} on {a:?}"
                );
            }
        }
        // Alt+Right / Ctrl+PageDown both resolve to Next; Alt+Left / Ctrl+PageUp to Prev.
        assert_eq!(
            b.lookup(Key::ArrowRight, Modifiers::ALT),
            Some(Action::Next)
        );
        assert_eq!(b.lookup(Key::PageDown, Modifiers::CTRL), Some(Action::Next));
        // Three-modifier chords round-trip.
        let mut c = b;
        c.add(Action::Keys, "Ctrl+Alt+Shift+K").unwrap();
        assert_eq!(
            c.lookup(Key::K, Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT),
            Some(Action::Keys)
        );
    }
    #[test]
    fn rebind_roundtrip_and_alt_arrows() {
        let mut b = Bindings::default();
        assert_eq!(b.lookup(Key::ArrowLeft, Modifiers::ALT), Some(Action::Prev));
        assert_eq!(
            b.lookup(Key::ArrowRight, Modifiers::ALT),
            Some(Action::Next)
        );
        assert_eq!(b.lookup(Key::PageUp, Modifiers::CTRL), Some(Action::Prev));
        assert_eq!(b.lookup(Key::PageDown, Modifiers::CTRL), Some(Action::Next));
        assert!(b.add(Action::New, "Ctrl+Shift+F").is_err());
        b.add(Action::New, "Alt+T").unwrap();
        b.add(Action::New, "Ctrl+Alt+T").unwrap();
        let encoded = serde_json::to_string(&b).unwrap();
        let b: Bindings = serde_json::from_str(&encoded).unwrap();
        assert_eq!(b.lookup(Key::T, Modifiers::ALT), Some(Action::New));
        assert_eq!(
            b.lookup(Key::T, Modifiers::CTRL | Modifiers::ALT),
            Some(Action::New)
        );
        assert!(b
            .labels(Action::New)
            .contains(&default_value(Action::New).to_owned()));
        assert!(b.labels(Action::New).contains(&"Alt+T".to_owned()));
        let legacy: Bindings = serde_json::from_str(r#"{"New":"Ctrl+Shift+F5"}"#).unwrap();
        assert_eq!(legacy.label(Action::New), "Ctrl+Shift+F5");
        let imported = Bindings::import_json(&b.export_json()).unwrap();
        assert_eq!(imported.lookup(Key::T, Modifiers::ALT), Some(Action::New));
    }
}
