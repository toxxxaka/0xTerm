use egui::{Color32, CursorIcon, Key, Rect, Sense, Ui};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Projects,
    Settings,
    Sidebar,
    Find,
    Blocks,
    Spaces,
    Tasks,
    Daemon,
    Detach,
    Ssh,
    Save,
    Profiles,
    Scheme,
    Broadcast,
    Custom,
    Snippets,
    Isolate,
    Forget,
    New,
    Right,
    Down,
    Next,
    Prev,
    Focus,
    Rename,
    Label,
    Prompt,
    Copy,
    Paste,
    Close,
    CloseTab,
    Palette,
    Keys,
    Tunnels,
    Logs,
    Containers,
    Duplicate,
    PinTab,
    TabColor,
    CloseOthers,
    CloseLeft,
    CloseRight,
    Reopen,
    Backup,
    Update,
    Sftp,
}
use Action::*;
pub const COMMANDS: &[(Action, &str, &str, Key)] = &[
    (Projects, "Проекты", "Ctrl+Shift+F5", Key::F5),
    (Settings, "Центр настроек", "Ctrl+,", Key::Comma),
    (Sidebar, "Боковая панель", "Ctrl+Shift+A", Key::A),
    (Find, "Поиск по выводу", "Ctrl+Shift+F", Key::F),
    (Blocks, "Command Blocks", "Ctrl+Shift+M", Key::M),
    (Spaces, "Рабочие пространства", "Ctrl+Shift+F2", Key::F2),
    (Tasks, "Фоновые задачи", "Ctrl+Shift+F3", Key::F3),
    (Daemon, "Управление демоном", "Ctrl+Shift+F4", Key::F4),
    (New, "Новая вкладка", "Ctrl+Shift+T", Key::T),
    (Right, "Разделить справа", "Ctrl+Shift+D", Key::D),
    (Down, "Разделить снизу", "Ctrl+Shift+E", Key::E),
    (Focus, "Следующая панель", "Ctrl+Shift+O", Key::O),
    (Next, "Следующая вкладка", "Alt+Right", Key::ArrowRight),
    (Prev, "Предыдущая вкладка", "Alt+Left", Key::ArrowLeft),
    (Rename, "Переименовать вкладку", "Ctrl+Shift+R", Key::R),
    (Label, "Переименовать панель", "Ctrl+Shift+L", Key::L),
    (
        Prompt,
        "Настроить приглашение (prompt)",
        "Ctrl+Shift+U",
        Key::U,
    ),
    (Ssh, "SSH · hosts and connections", "Ctrl+Shift+J", Key::J),
    (Save, "Сохранить сессию", "Ctrl+Shift+S", Key::S),
    (Forget, "Забыть сохранённую сессию", "Ctrl+Shift+Y", Key::Y),
    (Profiles, "Новая вкладка · оболочки", "Ctrl+Shift+N", Key::N),
    (Isolate, "Контейнер · изоляция", "Ctrl+Shift+I", Key::I),
    (Scheme, "Темы терминала", "Ctrl+Shift+H", Key::H),
    (Broadcast, "Трансляция ввода", "Ctrl+Shift+B", Key::B),
    (Custom, "Snippets", "Ctrl+Shift+K", Key::K),
    (Snippets, "Мастерская сниппетов", "Ctrl+Alt+K", Key::K),
    (Copy, "Копировать", "Ctrl+Shift+C", Key::C),
    (Paste, "Вставить", "Ctrl+Shift+V", Key::V),
    (Close, "Закрыть панель", "Ctrl+Shift+W", Key::W),
    (CloseTab, "Закрыть вкладку", "Ctrl+Shift+Q", Key::Q),
    (
        Detach,
        "Отсоединить окно · оставить процессы",
        "Ctrl+Shift+F12",
        Key::F12,
    ),
    (Palette, "Палитра команд", "Ctrl+Shift+P", Key::P),
    (Keys, "SSH-ключи", "Ctrl+Shift+F8", Key::F8),
    (
        Tunnels,
        "Проброс портов и туннели",
        "Ctrl+Shift+F6",
        Key::F6,
    ),
    (Logs, "Журналы и диагностика", "Ctrl+Shift+F7", Key::F7),
    (Containers, "Контейнеры", "Ctrl+Shift+F9", Key::F9),
    (Duplicate, "Дублировать вкладку", "Ctrl+Shift+G", Key::G),
    (PinTab, "Закрепить вкладку", "Ctrl+Shift+X", Key::X),
    (TabColor, "Цвет вкладки", "Ctrl+Alt+O", Key::O),
    (
        CloseOthers,
        "Закрыть другие вкладки",
        "Ctrl+Shift+F10",
        Key::F10,
    ),
    (CloseLeft, "Закрыть вкладки слева", "Ctrl+Shift+F1", Key::F1),
    (
        CloseRight,
        "Закрыть вкладки справа",
        "Ctrl+Shift+F11",
        Key::F11,
    ),
    (Reopen, "Вернуть закрытую вкладку", "Ctrl+Shift+Z", Key::Z),
    (
        Backup,
        "Резервные копии и восстановление",
        "Ctrl+Alt+B",
        Key::B,
    ),
    (Update, "Проверить обновления", "Ctrl+Alt+U", Key::U),
    (Sftp, "SFTP · файлы по SSH", "Ctrl+Alt+S", Key::S),
];
#[cfg(test)]
use egui::Modifiers;
#[cfg(test)]
pub fn shortcut(key: Key, mods: Modifiers) -> Option<Action> {
    crate::shortcuts::Bindings::default().lookup(key, mods)
}
pub fn menu(ui: &mut Ui, tab: bool, action: &mut Option<Action>) {
    for &(a, title, _, _) in COMMANDS {
        if matches!(
            a,
            Projects
                | Sidebar
                | Settings
                | Spaces
                | Tasks
                | Daemon
                | Forget
                | Scheme
                | Custom
                | Isolate
                | Profiles
                | Broadcast
        ) {
            continue;
        }
        if tab && !matches!(a, New | Rename | Right | Down | CloseTab | Palette) {
            continue;
        }
        if matches!(a, Rename | Close | Palette) {
            ui.separator();
        }
        if ui
            .add(egui::Button::new(title).shortcut_text(crate::shortcuts::hint(ui, a)))
            .clicked()
        {
            *action = Some(a);
            ui.close();
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Tree {
    Leaf(usize),
    Split {
        horizontal: bool,
        fraction: f32,
        children: Box<[Tree; 2]>,
    },
}
impl Tree {
    pub fn split(&mut self, active: usize, new: usize, horizontal: bool) {
        match self {
            Self::Leaf(id) if *id == active => {
                *self = Self::Split {
                    horizontal,
                    fraction: 0.5,
                    children: Box::new([Self::Leaf(active), Self::Leaf(new)]),
                }
            }
            Self::Split { children, .. } => {
                for child in children.iter_mut() {
                    child.split(active, new, horizontal);
                }
            }
            _ => {}
        }
    }
    // Return true when this subtree has become empty.
    pub fn remove(&mut self, id: usize) -> bool {
        match self {
            Self::Leaf(n) => *n == id,
            Self::Split { children, .. } => {
                for i in 0..2 {
                    if children[i].remove(id) {
                        *self = std::mem::replace(&mut children[1 - i], Self::Leaf(0));
                        break;
                    }
                }
                false
            }
        }
    }
    pub fn layout(&mut self, ui: &mut Ui, rect: Rect, out: &mut Vec<(usize, Rect)>) {
        match self {
            Self::Leaf(n) => out.push((*n, rect)),
            Self::Split {
                horizontal,
                fraction,
                children,
            } => {
                let axis = usize::from(!*horizontal);
                let mut a = rect;
                let mut b = rect;
                let mut gap = rect;
                let size = rect.size()[axis];
                let mid = rect.min[axis] + size * *fraction;
                let half = 2.5_f32.min(size * 0.1);
                a.max[axis] = mid - half;
                gap.min[axis] = mid - half;
                b.min[axis] = mid + half;
                gap.max[axis] = mid + half;
                let r = ui
                    .interact(gap, ui.next_auto_id(), Sense::drag())
                    .on_hover_cursor(if *horizontal {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::ResizeVertical
                    });
                ui.skip_ahead_auto_ids(1);
                if r.dragged() && size > 0. {
                    *fraction = (*fraction + r.drag_delta()[axis] / size).clamp(0.15, 0.85);
                    ui.ctx().request_repaint();
                }
                ui.painter().rect_filled(
                    gap,
                    0.,
                    if r.hovered() || r.dragged() {
                        crate::colors::CURSOR
                    } else {
                        Color32::from_rgb(46, 53, 70)
                    },
                );
                children[0].layout(ui, a, out);
                children[1].layout(ui, b, out);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_close_preserves_sibling() {
        let mut t = Tree::Leaf(1);
        t.split(1, 2, true);
        t.split(2, 3, false);
        assert!(!t.remove(1));
        assert!(!t.remove(3));
        assert!(matches!(t, Tree::Leaf(2)));
    }
    #[test]
    fn tab_shortcut() {
        assert_eq!(
            shortcut(Key::T, Modifiers::CTRL | Modifiers::SHIFT),
            Some(New)
        );
        assert_eq!(shortcut(Key::T, Modifiers::CTRL), None);
    }
}
