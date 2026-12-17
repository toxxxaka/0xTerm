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
pub(crate) fn is_modifier_key(key: Key) -> bool {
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
fn key_name(key: Key) -> &'static str {
    match key {
        Key::PageDown => "PgDn",
        Key::PageUp => "PgUp",
        Key::Comma => ",",
        k => k.name(),
    }
}
fn parse_key(name: &str) -> Option<Key> {
    match name {
        "PgDn" => return Some(Key::PageDown),
        "PgUp" => return Some(Key::PageUp),
        "," => return Some(Key::Comma),
        _ => {}
    }
    if let Some(f) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return match f {
            1 => Some(Key::F1),
            2 => Some(Key::F2),
            3 => Some(Key::F3),
            4 => Some(Key::F4),
            5 => Some(Key::F5),
            6 => Some(Key::F6),
            7 => Some(Key::F7),
            8 => Some(Key::F8),
            9 => Some(Key::F9),
            10 => Some(Key::F10),
            11 => Some(Key::F11),
            12 => Some(Key::F12),
            _ => None,
        };
    }
    if name.len() == 1 {
        let c = name.chars().next().unwrap();
        if c.is_ascii_uppercase() {
            return match c {
                'A' => Some(Key::A),
                'B' => Some(Key::B),
                'C' => Some(Key::C),
                'D' => Some(Key::D),
                'E' => Some(Key::E),
                'F' => Some(Key::F),
                'G' => Some(Key::G),
                'H' => Some(Key::H),
                'I' => Some(Key::I),
                'J' => Some(Key::J),
                'K' => Some(Key::K),
                'L' => Some(Key::L),
                'M' => Some(Key::M),
                'N' => Some(Key::N),
                'O' => Some(Key::O),
                'P' => Some(Key::P),
                'Q' => Some(Key::Q),
                'R' => Some(Key::R),
                'S' => Some(Key::S),
                'T' => Some(Key::T),
                'U' => Some(Key::U),
                'V' => Some(Key::V),
                'W' => Some(Key::W),
                'X' => Some(Key::X),
                'Y' => Some(Key::Y),
                'Z' => Some(Key::Z),
                _ => None,
            };
        }
        return match c {
            '0' => Some(Key::Num0),
            '1' => Some(Key::Num1),
            '2' => Some(Key::Num2),
            '3' => Some(Key::Num3),
            '4' => Some(Key::Num4),
            '5' => Some(Key::Num5),
            '6' => Some(Key::Num6),
            '7' => Some(Key::Num7),
            '8' => Some(Key::Num8),
            '9' => Some(Key::Num9),
            _ => None,
        };
    }
    Key::from_name(name)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}
impl Chord {
    pub fn new(key: Key, m: Modifiers) -> Option<Self> {
        if is_modifier_key(key) || m.mac_cmd || (!m.ctrl && !m.alt) {
            return None;
        }
        Some(Self {
            ctrl: m.ctrl,
            alt: m.alt,
            shift: m.shift,
            key,
        })
    }
    pub fn label(&self) -> String {
        format!(
            "{}{}{}{}",
            if self.ctrl { "Ctrl+" } else { "" },
            if self.alt { "Alt+" } else { "" },
            if self.shift { "Shift+" } else { "" },
            key_name(self.key)
        )
    }
}
/// Parse and canonicalize a configured chord. Rejects modifier-only keys
/// (for example the legacy v1.0.2 capture bug `Alt+AltLeft` or `Alt`),
/// duplicate/unknown modifiers, and modifier-less chords.
pub(crate) fn normalize_chord(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let parts: Vec<&str> = text.split('+').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let key_token = *parts.last()?;
    for p in &parts[..parts.len() - 1] {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                if ctrl {
                    return None;
                }
                ctrl = true;
            }
            "alt" => {
                if alt {
                    return None;
                }
                alt = true;
            }
            "shift" => {
                if shift {
                    return None;
                }
                shift = true;
            }
            _ => return None,
        }
    }
    let key = parse_key(key_token)?;
    Chord::new(
        key,
        Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: false,
            command: ctrl,
        },
    )
    .map(|c| c.label())
}
fn chord(key: Key, m: Modifiers) -> String {
    Chord::new(key, m).map(|c| c.label()).unwrap_or_default()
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
        let event = Chord::new(key, m)?;
        let event_label = event.label();
        COMMANDS
            .iter()
            .find(|c| {
                self.labels(c.0)
                    .iter()
                    .any(|l| normalize_chord(l).as_deref() == Some(event_label.as_str()))
            })
            .map(|c| c.0)
    }
    /// Migrate legacy/imported preferences: drop modifier-only or malformed
    /// chords, normalize valid ones, remove duplicate assignments across
    /// actions (first action in COMMANDS order wins) and restore defaults when
    /// a legacy entry consisted only of invalid captured modifier chords.
    pub fn sanitize(&mut self) -> usize {
        let mut used = std::collections::HashSet::new();
        let mut changes = 0;
        let mut to_remove = Vec::new();
        for &(a, _, _, _) in COMMANDS {
            let key = format!("{a:?}");
            let Some(raw) = self.0.get(&key).cloned() else {
                continue;
            };
            let was_empty = raw.is_empty();
            let mut clean = Vec::new();
            for label in raw {
                match normalize_chord(&label) {
                    Some(norm) => {
                        if used.insert(norm.clone()) {
                            if norm != label {
                                changes += 1;
                            }
                            if !clean.contains(&norm) {
                                clean.push(norm);
                            }
                        } else {
                            crate::logging::system(
                                "WARN",
                                "shortcuts",
                                "binding.duplicate",
                                &format!("action={a:?} chord={norm}"),
                            );
                            changes += 1;
                        }
                    }
                    None => {
                        crate::logging::system(
                            "WARN",
                            "shortcuts",
                            "binding.invalid",
                            &format!(
                                "action={a:?} chord={:?}",
                                label.chars().take(64).collect::<String>()
                            ),
                        );
                        changes += 1;
                    }
                }
            }
            if clean.is_empty() && !was_empty {
                // Legacy modifier-only capture: restore the action default.
                to_remove.push(key);
            } else if clean != self.0[&key] {
                self.0.insert(key, clean);
            }
        }
        for (key, raw) in &self.0 {
            if !COMMANDS.iter().any(|c| format!("{:?}", c.0) == *key) {
                let _ = raw;
                to_remove.push(key.clone());
                changes += 1;
            }
        }
        for key in to_remove {
            self.0.remove(&key);
        }
        changes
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
        let s = normalize_chord(s).ok_or_else(|| format!("Invalid shortcut chord: {s}"))?;
        if let Some(other) = self.conflict(a, &s) {
            return Err(format!("{s} already assigned to {}", other_title(other)));
        }
        let mut list = self.labels(a);
        if !list.iter().any(|l| l == &s) {
            list.push(s);
        }
        self.0.insert(format!("{a:?}"), list);
        Ok(())
    }
    pub fn remove(&mut self, a: Action, s: &str) {
        let mut list = self.labels(a);
        let target = normalize_chord(s);
        list.retain(|l| Some(l.clone()) != target);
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
        let mut normalized = std::collections::BTreeMap::new();
        let mut used = std::collections::HashSet::new();
        for (k, list) in b.0 {
            if !COMMANDS.iter().any(|c| format!("{:?}", c.0) == k) {
                return Err(format!("Unknown shortcut action {k}"));
            }
            let mut clean = Vec::new();
            for s in list {
                let norm =
                    normalize_chord(&s).ok_or_else(|| format!("Invalid shortcut chord {s}"))?;
                if !used.insert(norm.clone()) {
                    return Err(format!("Duplicate shortcut chord {norm}"));
                }
                clean.push(norm);
            }
            normalized.insert(k, clean);
        }
        b.0 = normalized;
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
                } else if let Some(chord) = normalize_chord(&chord(key, m)) {
                    match self.add(a, &chord) {
                        Ok(()) => {
                            *capture = None;
                            error.clear();
                        }
                        Err(e) => *error = e,
                    }
                } else {
                    *error =
                        "Invalid chord: press a non-modifier key together with Ctrl or Alt".into();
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

#[cfg(test)]
mod v104_regressions {
    use super::*;
    #[test]
    fn legacy_modifier_only_bindings_are_migrated_and_never_dispatch() {
        let mut b: Bindings = serde_json::from_str(
            r#"{"Next":"Alt+AltLeft","Palette":"Ctrl+ControlLeft","Settings":"Alt"}"#,
        )
        .unwrap();
        assert!(b.sanitize() > 0);
        assert!(
            b.0.is_empty(),
            "invalid legacy entries restored to defaults: {:?}",
            b.0
        );
        assert_eq!(
            b.lookup(Key::ArrowRight, Modifiers::ALT),
            Some(Action::Next)
        );
        // Pressing modifier-only keys never resolves an action.
        for key in [
            Key::AltLeft,
            Key::AltRight,
            Key::ControlLeft,
            Key::ControlRight,
            Key::ShiftLeft,
            Key::ShiftRight,
        ] {
            for m in [
                Modifiers::NONE,
                Modifiers::ALT,
                Modifiers::CTRL,
                Modifiers::SHIFT,
            ] {
                assert_eq!(b.lookup(key, m), None, "modifier key {key:?} with {m:?}");
            }
        }
    }
    #[test]
    fn ordinary_typing_never_dispatches_and_exact_modifiers_required() {
        let b = Bindings::default();
        let mut keys = vec![
            Key::A,
            Key::C,
            Key::D,
            Key::E,
            Key::F,
            Key::H,
            Key::I,
            Key::J,
            Key::K,
            Key::L,
            Key::M,
            Key::N,
            Key::O,
            Key::P,
            Key::Q,
            Key::R,
            Key::S,
            Key::T,
            Key::U,
            Key::V,
            Key::W,
            Key::X,
            Key::Y,
            Key::Z,
            Key::Num0,
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
            Key::Comma,
            Key::Period,
            Key::Minus,
            Key::Enter,
            Key::Space,
            Key::Backspace,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::F6,
            Key::F7,
            Key::F8,
        ];
        for key in keys.drain(..) {
            for m in [Modifiers::NONE, Modifiers::SHIFT] {
                assert_eq!(b.lookup(key, m), None, "ordinary key {key:?} mods {m:?}");
            }
        }
        // Ctrl+Shift+T is New, but Ctrl+T / Alt+T / Ctrl+Alt+T are not.
        assert_eq!(
            b.lookup(Key::T, Modifiers::CTRL | Modifiers::SHIFT),
            Some(Action::New)
        );
        assert_eq!(b.lookup(Key::T, Modifiers::CTRL), None);
        assert_eq!(b.lookup(Key::T, Modifiers::ALT), None);
        assert_eq!(b.lookup(Key::T, Modifiers::CTRL | Modifiers::ALT), None);
        assert_eq!(
            b.lookup(Key::K, Modifiers::CTRL | Modifiers::SHIFT),
            Some(Action::Custom)
        );
        assert_eq!(
            b.lookup(Key::K, Modifiers::CTRL | Modifiers::SHIFT | Modifiers::ALT),
            None
        );
    }
    #[test]
    fn duplicate_and_unknown_legacy_entries_sanitized() {
        let mut b: Bindings = serde_json::from_str(
            r#"{"New":["Ctrl+Shift+T"],"Palette":["Ctrl+Shift+T","Ctrl+Shift+P"],"OldAction":["Ctrl+Shift+O"]}"#,
        )
        .unwrap();
        assert!(b.sanitize() > 0);
        assert_eq!(b.labels(Action::New), vec!["Ctrl+Shift+T"]);
        assert_eq!(b.labels(Action::Palette), vec!["Ctrl+Shift+P"]);
        assert!(!b.0.contains_key("OldAction"));
        assert!(Bindings::import_json(r#"{"New":["Alt+AltLeft"]}"#).is_err());
        assert!(
            Bindings::import_json(r#"{"New":["Ctrl+Shift+T"],"Palette":["Ctrl+Shift+T"]}"#)
                .is_err()
        );
    }
}

#[cfg(test)]
mod v104_keyboard_tests {
    use super::*;
    use crate::keyboard::KeyboardState;
    use egui::Event;
    #[test]
    fn stale_modifier_event_is_blocked_by_tracker() {
        let b = Bindings::default();
        let mut kb = KeyboardState::default();
        kb.observe(&Event::ModifiersChanged(Modifiers::NONE));
        // A stale event claims Ctrl+Shift while no modifiers are held.
        let stale = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(b.lookup(Key::T, stale), Some(Action::New));
        assert!(!kb.allows_shortcut(Key::T, stale, false));
        // Real chord updates tracker and dispatches.
        kb.observe(&Event::ModifiersChanged(stale));
        assert!(kb.allows_shortcut(Key::T, stale, false));
        assert_eq!(b.lookup(Key::T, kb.tracked()), Some(Action::New));
        // Focus loss clears immediately.
        kb.observe(&Event::WindowFocused(false));
        assert!(!kb.tracked().ctrl && !kb.tracked().alt && !kb.tracked().shift);
        assert!(!kb.allows_shortcut(Key::T, stale, false));
    }
    #[test]
    fn alt_left_right_resolve_and_modifier_press_release_is_exact() {
        let b = Bindings::default();
        let mut kb = KeyboardState::default();
        kb.reset();
        kb.observe(&Event::ModifiersChanged(Modifiers::ALT));
        kb.observe(&Event::Key {
            key: Key::AltLeft,
            physical_key: Some(Key::AltLeft),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        });
        assert!(kb.allows_shortcut(Key::ArrowLeft, Modifiers::ALT, false));
        assert_eq!(b.lookup(Key::ArrowLeft, kb.tracked()), Some(Action::Prev));
        assert_eq!(b.lookup(Key::ArrowRight, kb.tracked()), Some(Action::Next));
        kb.observe(&Event::Key {
            key: Key::AltLeft,
            physical_key: Some(Key::AltLeft),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        kb.observe(&Event::ModifiersChanged(Modifiers::NONE));
        assert!(!kb.tracked().ctrl && !kb.tracked().alt && !kb.tracked().shift);
        assert_eq!(b.lookup(Key::ArrowRight, kb.tracked()), None);
        assert!(!kb.allows_shortcut(Key::ArrowRight, Modifiers::ALT, false));
    }
}
