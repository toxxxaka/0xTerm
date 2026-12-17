//! Deterministic keyboard modifier tracking and shortcut dispatch gating.
//!
//! egui/winit reports modifier state separately from key events. A missed
//! ModifiersChanged event, focus change or synthetic Windows transition can
//! leave a stale modifier bit in an event snapshot. The tracker observes
//! modifier key down/up events, ModifiersChanged and focus changes in order,
//! then shortcuts are dispatched only when event modifiers and tracked
//! modifiers agree exactly.
use egui::{Event, Key, Modifiers};

#[derive(Clone, Debug, Default)]
pub struct KeyboardState {
    pub alt_left: bool,
    pub alt_right: bool,
    pub ctrl_left: bool,
    pub ctrl_right: bool,
    pub shift_left: bool,
    pub shift_right: bool,
    pub super_left: bool,
    pub super_right: bool,
    synced: bool,
}

impl KeyboardState {
    pub fn reset(&mut self) {
        *self = Self {
            synced: true,
            ..Default::default()
        };
    }
    pub fn observe(&mut self, event: &Event) {
        match event {
            Event::ModifiersChanged(m) => {
                self.synced = true;
                // Keep right-side information when it is still held; otherwise
                // map the OS aggregate to the synthetic left side.
                self.alt_right = self.alt_right && m.alt;
                self.alt_left = m.alt && !self.alt_right;
                self.ctrl_right = self.ctrl_right && m.ctrl;
                self.ctrl_left = m.ctrl && !self.ctrl_right;
                self.shift_right = self.shift_right && m.shift;
                self.shift_left = m.shift && !self.shift_right;
                if !m.ctrl {
                    self.super_left = false;
                    self.super_right = false;
                }
            }
            Event::WindowFocused(focused) => {
                // Focus loss/gain must never leave a stale chord armed.
                let _ = focused;
                self.reset();
            }
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                if let Some(slot) = self.modifier_slot(*key) {
                    *slot = *pressed;
                    self.synced = true;
                    if !*pressed {
                        // Physical release is authoritative even if a
                        // ModifiersChanged event was dropped.
                        if !modifiers.alt {
                            self.alt_left = false;
                            self.alt_right = false;
                        }
                        if !modifiers.ctrl {
                            self.ctrl_left = false;
                            self.ctrl_right = false;
                        }
                        if !modifiers.shift {
                            self.shift_left = false;
                            self.shift_right = false;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fn modifier_slot(&mut self, key: Key) -> Option<&mut bool> {
        Some(match key {
            Key::AltLeft => &mut self.alt_left,
            Key::AltRight => &mut self.alt_right,
            Key::ControlLeft => &mut self.ctrl_left,
            Key::ControlRight => &mut self.ctrl_right,
            Key::ShiftLeft => &mut self.shift_left,
            Key::ShiftRight => &mut self.shift_right,
            Key::SuperLeft => &mut self.super_left,
            Key::SuperRight => &mut self.super_right,
            _ => return None,
        })
    }
    pub fn tracked(&self) -> Modifiers {
        Modifiers {
            alt: self.alt_left || self.alt_right,
            ctrl: self.ctrl_left || self.ctrl_right,
            shift: self.shift_left || self.shift_right,
            mac_cmd: false,
            command: self.ctrl_left || self.ctrl_right,
        }
    }
    /// Effective modifiers at a key event. When the OS has synced modifiers,
    /// the tracked state is authoritative and disagreement with the event
    /// snapshot vetoes shortcut dispatch.
    pub fn is_synced(&self) -> bool {
        self.synced
    }
    pub fn effective(&self, event_modifiers: Modifiers) -> Modifiers {
        if self.synced {
            self.tracked()
        } else {
            event_modifiers
        }
    }
    pub fn allows_shortcut(
        &self,
        key: Key,
        event_modifiers: Modifiers,
        key_is_modifier: bool,
    ) -> bool {
        if key_is_modifier {
            return false;
        }
        if self.synced {
            let tracked = self.tracked();
            if event_modifiers.alt != tracked.alt
                || event_modifiers.ctrl != tracked.ctrl
                || event_modifiers.shift != tracked.shift
                || event_modifiers.mac_cmd
            {
                return false;
            }
            // Windows AltGr is synthesized as RightAlt + LeftControl and
            // reports Ctrl+Alt. Never treat an AltGr printable combo as an
            // application shortcut; leave it for text/IME input.
            if self.alt_right && tracked.ctrl && tracked.alt && is_printable_key(key) {
                return false;
            }
            true
        } else {
            // Headless/unit-test RawInput may omit modifier events.
            !event_modifiers.mac_cmd
        }
    }
}
fn is_printable_key(key: Key) -> bool {
    matches!(
        key,
        Key::A
            | Key::B
            | Key::C
            | Key::D
            | Key::E
            | Key::F
            | Key::G
            | Key::H
            | Key::I
            | Key::J
            | Key::K
            | Key::L
            | Key::M
            | Key::N
            | Key::O
            | Key::P
            | Key::Q
            | Key::R
            | Key::S
            | Key::T
            | Key::U
            | Key::V
            | Key::W
            | Key::X
            | Key::Y
            | Key::Z
            | Key::Num0
            | Key::Num1
            | Key::Num2
            | Key::Num3
            | Key::Num4
            | Key::Num5
            | Key::Num6
            | Key::Num7
            | Key::Num8
            | Key::Num9
            | Key::Comma
            | Key::Period
            | Key::Minus
            | Key::Plus
            | Key::Equals
            | Key::Slash
            | Key::Backslash
            | Key::Semicolon
            | Key::Quote
            | Key::Colon
            | Key::Pipe
            | Key::Questionmark
            | Key::Exclamationmark
            | Key::OpenBracket
            | Key::CloseBracket
            | Key::OpenCurlyBracket
            | Key::CloseCurlyBracket
            | Key::Backtick
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modifier_release_and_focus_clear_immediately() {
        let mut k = KeyboardState::default();
        k.observe(&Event::ModifiersChanged(Modifiers::CTRL | Modifiers::SHIFT));
        k.observe(&Event::Key {
            key: Key::ControlLeft,
            physical_key: Some(Key::ControlLeft),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::SHIFT,
        });
        assert!(k.tracked().ctrl && k.tracked().shift && !k.tracked().alt);
        k.observe(&Event::Key {
            key: Key::ControlLeft,
            physical_key: Some(Key::ControlLeft),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert!(!k.tracked().ctrl && !k.tracked().alt && !k.tracked().shift);
        k.observe(&Event::ModifiersChanged(Modifiers::ALT));
        k.observe(&Event::WindowFocused(false));
        assert!(!k.tracked().ctrl && !k.tracked().alt && !k.tracked().shift);
    }
    #[test]
    fn stale_event_modifiers_never_dispatch() {
        let mut k = KeyboardState::default();
        k.reset();
        assert!(!k.allows_shortcut(Key::T, Modifiers::CTRL | Modifiers::SHIFT, false));
        k.observe(&Event::Key {
            key: Key::ControlLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        });
        k.observe(&Event::Key {
            key: Key::ShiftLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::SHIFT,
        });
        assert!(k.allows_shortcut(Key::T, Modifiers::CTRL | Modifiers::SHIFT, false));
        assert!(!k.allows_shortcut(Key::T, Modifiers::CTRL, false));
        assert!(!k.allows_shortcut(Key::ControlLeft, Modifiers::CTRL, true));
        k.observe(&Event::Key {
            key: Key::ShiftLeft,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::CTRL,
        });
        assert!(!k.allows_shortcut(Key::T, Modifiers::CTRL | Modifiers::SHIFT, false));
    }
    #[test]
    fn altgr_and_plain_keys_are_not_shortcuts() {
        let mut k = KeyboardState::default();
        k.reset();
        k.observe(&Event::Key {
            key: Key::AltRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        });
        let m = k.tracked();
        assert!(k.allows_shortcut(Key::ArrowRight, m, false));
        assert!(!k.allows_shortcut(Key::E, m | Modifiers::CTRL, false)); // mismatch anyway
        k.observe(&Event::Key {
            key: Key::ControlLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT | Modifiers::CTRL,
        });
        assert!(!k.allows_shortcut(Key::E, k.tracked(), false));
        k.observe(&Event::Key {
            key: Key::ControlLeft,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::ALT,
        });
        k.observe(&Event::Key {
            key: Key::AltRight,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert!(!k.tracked().ctrl && !k.tracked().alt && !k.tracked().shift);
        assert!(k.allows_shortcut(Key::A, k.tracked(), false));
    }
}
