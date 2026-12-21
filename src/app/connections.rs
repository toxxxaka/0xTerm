use super::*;
use crate::logging;
use crate::ssh::{self, AuthMethod, Connection, Direction, Forward, Mode};
use anyhow::{ensure, Context};

#[derive(Default)]
pub(super) struct Manager {
    pub(super) list: Vec<Connection>,
    order: Vec<usize>,
    filter: Option<(String, String, bool, bool, usize)>,
    draft: Connection,
    deleting: bool,
    editing: bool,
    compact: bool,
    favorites: bool,
    recent: bool,
    folder: String,
    saved_password: bool,
    saved_phrase: bool,
    remove_password: bool,
    remove_phrase: bool,
    probe: Option<std::sync::mpsc::Receiver<Result<ssh::ServerKey>>>,
    trust: Option<ssh::ServerKey>,
    test: Option<std::sync::mpsc::Receiver<String>>,
    message: String,
    search: String,
    import_path: String,
    export_path: String,
    fingerprints: String,
    tags_text: String,
}
fn host_search(ui: &mut Ui, search: &mut String, width: f32, english: bool) {
    ui.add(
        egui::TextEdit::singleline(search)
            .hint_text(if english {
                "Search hosts, tags or folders"
            } else {
                "Поиск по узлам, меткам и папкам"
            })
            .margin(egui::Margin::symmetric(10, 8))
            .desired_width(width),
    );
}

fn host_order(ui: &mut Ui, recent: &mut bool, english: bool) {
    egui::ComboBox::from_id_salt("host-order")
        .width(150.)
        .selected_text(if *recent {
            if english {
                "Recent first"
            } else {
                "Сначала недавние"
            }
        } else if english {
            "Name A–Z"
        } else {
            "По имени"
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(
                recent,
                false,
                if english {
                    "Name A–Z"
                } else {
                    "По имени"
                },
            );
            ui.selectable_value(
                recent,
                true,
                if english {
                    "Recent first"
                } else {
                    "Сначала недавние"
                },
            );
        });
}

impl Manager {
    pub(super) fn load(selected: Option<u64>) -> Result<Self> {
        let list = ssh::load()?;
        let draft = list
            .iter()
            .find(|c| Some(c.id) == selected)
            .or_else(|| list.first())
            .cloned()
            .unwrap_or_default();
        let tags_text = draft.tags.join(", ");
        Ok(Self {
            list,
            compact: true,
            draft,
            tags_text,
            ..Default::default()
        })
    }
    pub(super) fn edit_saved(&mut self, id: u64) {
        self.select(id);
        self.editing = true;
    }
    fn select(&mut self, id: u64) {
        if let Some(c) = self.list.iter().find(|c| c.id == id) {
            self.draft = c.clone();
        }
        self.saved_password = crate::vault::get_secret(&format!("ssh-password:{id}")).is_some();
        self.saved_phrase = crate::vault::get_secret(&format!("ssh-passphrase:{id}")).is_some();
        self.remove_password = false;
        self.remove_phrase = false;
        self.tags_text = self.draft.tags.join(", ");
        self.deleting = false;
        self.message.clear();
        self.fingerprints = self.draft.known_host_fingerprint().unwrap_or_default();
    }
    fn save(&mut self) -> Result<()> {
        self.filter = None;
        let mut c = self.draft.clone();
        c.name = c.name.trim().to_owned();
        c.host = c.host.trim().to_owned();
        c.user = c.user.trim().to_owned();
        c.proxy_jump = c.proxy_jump.trim().to_owned();
        c.folder = c.folder.trim().to_owned();
        c.tags = crate::snippets::parse_tags(&self.tags_text);
        c.validate()?;
        let mut list = ssh::load()?;
        ensure!(
            !list
                .iter()
                .any(|other| other.id != c.id && other.name.eq_ignore_ascii_case(&c.name)),
            "Host name already exists"
        );
        if c.id == 0 {
            c.id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_micros() as u64;
            ensure!(!list.iter().any(|p| p.id == c.id), "Save again");
            list.push(c.clone());
        } else {
            let entry = list
                .iter_mut()
                .find(|p| p.id == c.id)
                .context("Host was deleted")?;
            if (entry.host.as_str(), entry.port, entry.user.as_str())
                != (c.host.as_str(), c.port, c.user.as_str())
            {
                ensure!(
                    !self.saved_password,
                    "Remove the stored password and save before changing the SSH destination."
                );
            }
            if entry.identity != c.identity || entry.key_id != c.key_id {
                ensure!(
                    !self.saved_phrase,
                    "Remove the saved passphrase and save before changing identity."
                );
            }
            *entry = c.clone();
        }
        let mut metadata = c.clone();
        metadata.password.clear();
        metadata.passphrase.clear();
        *list.iter_mut().find(|x| x.id == c.id).unwrap() = metadata;
        ssh::save(&list)?;
        self.list = list;
        self.draft.id = c.id;
        ssh::store_secrets(&c)?;
        if self.remove_password {
            crate::vault::delete_secret(&format!("ssh-password:{}", c.id))?;
        }
        if self.remove_phrase {
            crate::vault::delete_secret(&format!("ssh-passphrase:{}", c.id))?;
        }
        self.select(c.id);
        self.deleting = false;
        self.message = "Saved (credentials stored separately in local vault)".into();
        Ok(())
    }
    fn editor(&mut self, ui: &mut Ui) {
        let c = &mut self.draft;
        let ink = design::Ink::of(ui);
        ui.colored_label(ink.accent, "Connection");
        egui::Grid::new("ssh-address")
            .num_columns(2)
            .show(ui, |ui| {
                for (name, field, hint) in [
                    ("Name", &mut c.name, "Connection name"),
                    ("Host / IP", &mut c.host, "srv.example or 10.0.0.5"),
                    ("Username", &mut c.user, "Default system user"),
                    ("Folder", &mut c.folder, "Prod/Web"),
                ] {
                    if name == "Tags" {
                        continue;
                    }
                    ui.label(name);
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .hint_text(hint)
                            .desired_width(300.),
                    );
                    ui.end_row();
                }
                ui.label("Port SSH");
                ui.add(egui::DragValue::new(&mut c.port).range(1..=65535));
                ui.end_row();
                ui.colored_label(ink.accent, "Authentication");
                ui.end_row();
                ui.label("Method");
                egui::ComboBox::from_id_salt("ssh-auth")
                    .selected_text(match c.auth {
                        AuthMethod::Key => "SSH key",
                        AuthMethod::Agent => "SSH agent",
                        AuthMethod::Password => "Password / keyboard-interactive",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.auth, AuthMethod::Key, "SSH key");
                        ui.selectable_value(&mut c.auth, AuthMethod::Agent, "SSH agent");
                        ui.selectable_value(
                            &mut c.auth,
                            AuthMethod::Password,
                            "Password / keyboard-interactive",
                        );
                    });
                ui.end_row();
                if c.auth == AuthMethod::Key {
                    let keys = crate::sshkeys::load().unwrap_or_default();
                    let selected_key = keys.iter().find(|k| k.id == c.key_id).cloned();
                    ui.label("Keychain identity");
                    egui::ComboBox::from_id_salt("host-key")
                        .selected_text(match &selected_key {
                            Some(k) => format!("Keychain · {}", k.name),
                            None => "External key file…".into(),
                        })
                        .width(300.)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.key_id, 0, "External key file…");
                            for k in keys {
                                if !k.private_path.is_empty()
                                    && ui
                                        .selectable_value(
                                            &mut c.key_id,
                                            k.id,
                                            format!("{} · {}", k.name, k.key_type),
                                        )
                                        .changed()
                                {
                                    c.identity = k.private_path.clone();
                                }
                            }
                        });
                    ui.end_row();
                    if c.key_id == 0 {
                        ui.label("Identity file");
                        let changed = ui
                            .add(
                                egui::TextEdit::singleline(&mut c.identity)
                                    .hint_text("Absolute path or ~/.ssh/id_ed25519")
                                    .desired_width(300.),
                            )
                            .changed();
                        if changed {
                            c.key_id = 0;
                        }
                        ui.end_row();
                    } else if let Some(k) = &selected_key {
                        ui.label("Resolved key");
                        ui.add(
                            egui::Label::new(
                                RichText::new(&k.private_path).font(design::mono(11.)),
                            )
                            .truncate(),
                        );
                        ui.end_row();
                    }
                }
                if c.auth != AuthMethod::Agent {
                    let (label, value, saved, remove) = if c.auth == AuthMethod::Key {
                        (
                            "Key passphrase",
                            &mut c.passphrase,
                            self.saved_phrase,
                            &mut self.remove_phrase,
                        )
                    } else {
                        (
                            "Password",
                            &mut c.password,
                            self.saved_password,
                            &mut self.remove_password,
                        )
                    };
                    ui.label(label);
                    ui.add_enabled(
                        !*remove,
                        egui::TextEdit::singleline(value)
                            .password(true)
                            .hint_text(if saved {
                                "Saved · type to replace"
                            } else {
                                "Not saved · enter to store in vault"
                            })
                            .desired_width(300.),
                    );
                    ui.end_row();
                    if saved {
                        ui.label("Vault");
                        ui.checkbox(remove, "Remove saved credential on save");
                        ui.end_row();
                    }
                }
                ui.label("Policy");
                ui.small(match c.auth {
                    AuthMethod::Password => "Password or keyboard-interactive only",
                    AuthMethod::Agent => "SSH agent only",
                    AuthMethod::Key if c.identity.is_empty() => {
                        "OpenSSH defaults · interactive fallback"
                    }
                    _ => "Selected identity · no password fallback",
                });
                ui.end_row();
                ui.colored_label(ink.accent, "SSH options");
                ui.end_row();
                ui.label("ProxyJump");
                ui.add(
                    egui::TextEdit::singleline(&mut c.proxy_jump)
                        .hint_text("bastion or user@jump:22")
                        .desired_width(300.),
                );
                ui.end_row();
                ui.label("Connect timeout / keepalive");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut c.timeout)
                            .range(1..=300)
                            .suffix(" s"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut c.keepalive)
                            .range(0..=3600)
                            .suffix(" s"),
                    );
                });
                ui.end_row();
                ui.label("Startup directory");
                ui.add(
                    egui::TextEdit::singleline(&mut c.startup_dir)
                        .hint_text("/var/log")
                        .desired_width(300.),
                );
                ui.end_row();
            });
        ui.horizontal(|ui| {
            ui.label("Tags");
            ui.add(
                egui::TextEdit::singleline(&mut self.tags_text)
                    .hint_text("prod, web, linux")
                    .desired_width(300.),
            );
        });
        ui.colored_label(ink.accent, "Advanced");
        ui.label("Startup commands (run after login, shell mode)");
        ui.add(
            egui::TextEdit::multiline(&mut c.startup_commands)
                .code_editor()
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.label("Environment (KEY=VALUE per line, sent with OpenSSH SetEnv)");
        ui.add(
            egui::TextEdit::multiline(&mut c.env_vars)
                .code_editor()
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.add(
            egui::TextEdit::multiline(&mut c.notes)
                .hint_text("Notes")
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.favorite, "Favorite");
            ui.checkbox(&mut c.reconnect, "Reconnect when restoring saved session");
        });
        ui.small("OpenSSH runs with -F none so unrelated ~/.ssh/config blocks cannot alter saved hosts. Host keys are verified by OpenSSH (StrictHostKeyChecking=ask; changed keys are rejected).");
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Port forwarding");
            if ui.button("+ Local").clicked() {
                c.forwards.push(Forward::default());
            }
            if ui.button("+ Remote").clicked() {
                c.forwards.push(Forward {
                    direction: Direction::Remote,
                    ..Default::default()
                });
            }
        });
        let mut remove = None;
        for (i, f) in c.forwards.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut f.name)
                            .hint_text("Name")
                            .desired_width(90.),
                    );
                    egui::ComboBox::from_id_salt(("fdir", i))
                        .selected_text(if f.direction == Direction::Local {
                            "Local -L"
                        } else {
                            "Remote -R"
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut f.direction, Direction::Local, "Local -L");
                            ui.selectable_value(&mut f.direction, Direction::Remote, "Remote -R");
                        });
                    ui.add(egui::TextEdit::singleline(&mut f.bind).desired_width(95.));
                    ui.add(egui::DragValue::new(&mut f.listen).range(1..=65535));
                    ui.label("→");
                    ui.add(egui::TextEdit::singleline(&mut f.host).desired_width(125.));
                    ui.add(egui::DragValue::new(&mut f.port).range(1..=65535));
                    ui.checkbox(&mut f.favorite, "★");
                    ui.checkbox(&mut f.auto_reconnect, "auto");
                    if ui.button("×").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            c.forwards.remove(i);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let mut enabled = c.socks.is_some();
            if ui.checkbox(&mut enabled, "SOCKS5 · 127.0.0.1").changed() {
                c.socks = enabled.then_some(1080);
            }
            if let Some(p) = &mut c.socks {
                ui.add(egui::DragValue::new(p).range(1..=65535));
            }
        });
        if c.socks.is_some() {
            ui.label("PAC domains (comma separated; subdomains included)");
            ui.add(
                egui::TextEdit::singleline(&mut c.domains)
                    .desired_width(f32::INFINITY)
                    .hint_text("example.org, internal.example.net"),
            );
        }
        ui.separator();
        ui.collapsing("Import / Export hosts", |ui| {
            ui.horizontal(|ui| {
                ui.label("OpenSSH config");
                ui.add(
                    egui::TextEdit::singleline(&mut self.import_path)
                        .hint_text("~/.ssh/config or path")
                        .desired_width(250.),
                );
                if ui.button("Import OpenSSH config").clicked() {
                    let path = self.import_path.trim();
                    if !path.is_empty() {
                        let expanded = if let Some(rel) = path.strip_prefix("~/") {
                            if cfg!(windows) {
                                std::env::var("USERPROFILE")
                                    .map(|h| std::path::PathBuf::from(h).join(rel))
                                    .unwrap_or_else(|_| path.into())
                            } else {
                                std::env::var("HOME")
                                    .map(|h| std::path::PathBuf::from(h).join(rel))
                                    .unwrap_or_else(|_| path.into())
                            }
                        } else {
                            std::path::PathBuf::from(path)
                        };
                        match std::fs::read_to_string(&expanded) {
                            Ok(text) => {
                                let imported = ssh::import_openssh_config(&text);
                                match ssh::load() {
                                    Ok(mut all) => {
                                        let mut added = 0;
                                        for mut c in imported {
                                            if all
                                                .iter()
                                                .any(|h| h.name.eq_ignore_ascii_case(&c.name))
                                            {
                                                continue;
                                            }
                                            c.id = std::time::SystemTime::now()
                                                .duration_since(std::time::UNIX_EPOCH)
                                                .map(|d| d.as_micros() as u64)
                                                .unwrap_or(1)
                                                + added as u64;
                                            all.push(c);
                                            added += 1;
                                        }
                                        let _ = ssh::save(&all);
                                        self.list = all;
                                        self.message = format!("Imported {added} hosts");
                                    }
                                    Err(e) => self.message = format!("Import failed: {e:#}"),
                                }
                            }
                            Err(e) => self.message = format!("Read failed: {e}"),
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Export JSON");
                ui.add(
                    egui::TextEdit::singleline(&mut self.export_path)
                        .hint_text("Path e.g. hosts-export.json")
                        .desired_width(250.),
                );
                if ui.button("Export hosts").clicked() {
                    let path = self.export_path.trim();
                    if !path.is_empty() {
                        match ssh::load().and_then(|l| {
                            crate::session::atomic(
                                std::path::Path::new(path),
                                &serde_json::to_vec_pretty(&l)?,
                            )
                        }) {
                            Ok(()) => {
                                self.message = format!(
                                    "Exported {} hosts (secrets not exported)",
                                    self.list.len()
                                )
                            }
                            Err(e) => self.message = format!("Export failed: {e:#}"),
                        }
                    }
                }
            });
        });
    }
}

impl TerminalApp {
    pub(super) fn connections(&mut self, ui: &mut Ui) -> Result<bool> {
        let connected: Vec<_> = self
            .tabs
            .iter()
            .flat_map(|t| &t.panes)
            .filter_map(|p| match p.profile {
                Profile::Ssh { id, .. } if p.process_status.is_none() => Some(id),
                _ => None,
            })
            .collect();
        let current = self.tab().pane();
        let active = if let Profile::Ssh { id, mode } = current.profile {
            Some((id, mode, current.process_status.is_none()))
        } else {
            None
        };
        let activity = self.extras.prefs.activity.clone();
        let m = &mut self.extras.ssh;
        let mut launch = None;
        let mut launch_split = None;
        let mut save = false;
        if let Some(rx) = &m.test {
            if let Ok(msg) = rx.try_recv() {
                m.message = msg;
                m.test = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some(rx) = &m.probe {
            match rx.try_recv() {
                Ok(res) => {
                    m.probe = None;
                    m.message.clear();
                    m.trust = Some(res?);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    m.probe = None;
                    m.message = "Server key check interrupted".into();
                }
                _ => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        if let Some(key) = &m.trust {
            if let Some(accept) = confirm(
                ui.ctx(),
                "trust-ssh",
                "Verify server identity",
                &key.description(),
                "Trust this key",
            ) {
                let key = m.trust.take().unwrap();
                if accept {
                    key.trust()?;
                    m.fingerprints = m.draft.known_host_fingerprint().unwrap_or_default();
                    m.message = "Server key saved".into();
                }
            }
        }
        let english = self.extras.prefs.appearance.english;
        let tr = |en: &'static str, ru: &'static str| if english { en } else { ru };
        if !m.editing {
            let mut selected = None;
            let wide = ui.available_width() >= 880.;
            let mut new_host = false;
            if wide {
                ui.horizontal(|ui| {
                    new_host = ui
                        .add(reference::primary_ui(ui, tr("+ New host", "+ Новый узел")))
                        .clicked();
                    host_search(ui, &mut m.search, 260., english);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        reference::tabs(
                            ui,
                            &mut m.compact,
                            &[
                                (false, tr("Cards", "Карточки")),
                                (true, tr("List", "Список")),
                            ],
                        );
                        ui.toggle_value(&mut m.favorites, tr("★ Favorites", "★ Избранное"));
                        host_order(ui, &mut m.recent, english);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    new_host = ui
                        .add(reference::primary_ui(ui, tr("+ New host", "+ Новый узел")))
                        .clicked();
                    let width = (ui.available_width() - 4.).max(120.);
                    host_search(ui, &mut m.search, width, english);
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    host_order(ui, &mut m.recent, english);
                    ui.toggle_value(&mut m.favorites, tr("★ Favorites", "★ Избранное"));
                    reference::tabs(
                        ui,
                        &mut m.compact,
                        &[
                            (false, tr("Cards", "Карточки")),
                            (true, tr("List", "Список")),
                        ],
                    );
                });
            }
            if new_host {
                m.draft = Connection::default();
                m.tags_text.clear();
                m.saved_password = false;
                m.saved_phrase = false;
                m.remove_password = false;
                m.remove_phrase = false;
                m.editing = true;
                m.message.clear();
                m.fingerprints.clear();
                m.deleting = false;
            }
            let folders = m
                .list
                .iter()
                .filter(|h| !h.folder.is_empty())
                .map(|h| h.folder.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            if !folders.is_empty() {
                ui.add_space(8.);
                let mut options: Vec<(String, &str)> =
                    vec![(String::new(), tr("All folders", "Все папки"))];
                options.extend(folders.iter().map(|f| (f.clone(), f.as_str())));
                if reference::tabs(ui, &mut m.folder, &options) {
                    m.message.clear();
                }
            }
            if !m.message.is_empty() {
                ui.label(&m.message);
            }
            ui.add_space(10.);
            let filter = (
                m.search.to_lowercase(),
                m.folder.clone(),
                m.favorites,
                m.recent,
                m.list.len(),
            );
            if m.filter.as_ref() != Some(&filter) {
                let q = &filter.0;
                m.order = m
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| {
                        (!m.favorites || h.favorite)
                            && (m.folder.is_empty() || h.folder == m.folder)
                            && (q.is_empty()
                                || [&h.name, &h.host, &h.user, &h.folder]
                                    .into_iter()
                                    .chain(h.tags.iter())
                                    .any(|field| field.to_lowercase().contains(q)))
                    })
                    .map(|(i, _)| i)
                    .collect();
                m.order.sort_by_cached_key(|&i| {
                    let h = &m.list[i];
                    (
                        !h.favorite,
                        std::cmp::Reverse(if m.recent { h.last_used } else { 0 }),
                        h.name.to_lowercase(),
                    )
                });
                m.filter = Some(filter);
            }
            let rows = &m.order;
            if rows.is_empty() {
                design::empty(
                    ui,
                    if m.list.is_empty() {
                        tr("No saved hosts", "Нет сохранённых узлов")
                    } else {
                        tr("No matches", "Нет совпадений")
                    },
                    if m.list.is_empty() {
                        tr(
                            "Add a host to open a terminal, browse files or forward ports.",
                            "Добавьте узел для работы с терминалом, файлами или портами.",
                        )
                    } else {
                        tr(
                            "Try a different name, folder or tag.",
                            "Измените имя, папку или метку.",
                        )
                    },
                );
            }
            if m.compact && !rows.is_empty() {
                let current = rows
                    .iter()
                    .copied()
                    .find(|&idx| m.list[idx].id == m.draft.id)
                    .unwrap_or(rows[0]);
                let h = &m.list[current];
                reference::pair(ui, 0.42, |ui, right| {
                    if !right {
                        reference::panel(ui, false).show(ui, |ui| {
                            ui.label(
                                RichText::new(tr("Directory", "Каталог"))
                                    .size(design::SECTION)
                                    .strong(),
                            );
                            reference::caption(
                                ui,
                                &if rows.len() == 1 {
                                    tr("1 host", "1 узел").to_string()
                                } else if english {
                                    format!("{} hosts", rows.len())
                                } else {
                                    format!("{} узлов", rows.len())
                                },
                            );
                            ui.add_space(6.);
                            egui::ScrollArea::vertical()
                                .id_salt(("host-directory", &m.filter))
                                .max_height(ui.available_height().clamp(200., 620.))
                                .show_rows(ui, 62., rows.len(), |ui, range| {
                                    for &idx in &rows[range] {
                                        let item = &m.list[idx];
                                        let addr = format!(
                                            "{}{}{}:{}",
                                            item.user,
                                            if item.user.is_empty() { "" } else { "@" },
                                            item.host,
                                            item.port
                                        );
                                        let title = format!(
                                            "{}{}",
                                            if item.favorite { "★  " } else { "" },
                                            item.name
                                        );
                                        let r = reference::row(ui, idx == current, &title, &addr);
                                        if r.double_clicked() {
                                            selected = Some((item.id, 0));
                                        } else if r.clicked() {
                                            m.draft = item.clone();
                                        }
                                        r.context_menu(|ui| {
                                            for (i, title) in [
                                                (0, tr("Connect", "Подключить")),
                                                (1, tr("Edit", "Изменить")),
                                                (3, tr("Duplicate", "Дублировать")),
                                                (4, tr("Delete…", "Удалить…")),
                                                (5, tr("Toggle favorite", "Избранное")),
                                                (
                                                    6,
                                                    tr(
                                                        "Copy SSH command",
                                                        "Копировать команду SSH",
                                                    ),
                                                ),
                                                (7, "SFTP"),
                                                (8, tr("Keychain", "Ключи SSH")),
                                                (9, tr("Port forwarding", "Проброс портов")),
                                            ] {
                                                if ui.button(title).clicked() {
                                                    selected = Some((item.id, i));
                                                    ui.close();
                                                }
                                            }
                                        });
                                    }
                                });
                        });
                        return;
                    }
                    let online = connected.contains(&h.id);
                    reference::panel(ui, true).show(ui, |ui| {
                        if online {
                            reference::status(
                                ui,
                                tr("Connected", "Подключено"),
                                design::Ink::of(ui).accent,
                            );
                        } else {
                            reference::status(
                                ui,
                                tr("SSH  ·  Offline", "SSH  ·  Нет подключения"),
                                design::Ink::of(ui).subtle,
                            );
                        }
                        ui.add_space(2.);
                        ui.label(RichText::new(&h.name).size(design::SECTION + 2.).strong());
                        ui.monospace(format!(
                            "{}{}{}:{}",
                            h.user,
                            if h.user.is_empty() { "" } else { "@" },
                            h.host,
                            h.port
                        ));
                        ui.add_space(8.);
                        reference::actions(ui, |ui| {
                            if ui
                                .add(reference::primary_ui(ui, tr("Connect", "Подключить")))
                                .clicked()
                            {
                                selected = Some((h.id, 0));
                            }
                            for (i, title) in [
                                (7, "SFTP"),
                                (2, tr("Split", "Разделить")),
                                (1, tr("Edit", "Изменить")),
                            ] {
                                if ui.button(title).clicked() {
                                    selected = Some((h.id, i));
                                }
                            }
                        });
                        ui.add_space(10.);
                        ui.separator();
                        ui.add_space(8.);
                        let auth_label = match h.auth {
                            AuthMethod::Password => tr("Password", "Пароль").to_owned(),
                            AuthMethod::Agent => "SSH Agent".to_owned(),
                            AuthMethod::Key => {
                                if h.key_id != 0 {
                                    crate::sshkeys::load()
                                        .ok()
                                        .and_then(|l| l.into_iter().find(|k| k.id == h.key_id))
                                        .map(|k| format!("Keychain · {}", k.name))
                                        .unwrap_or_else(|| {
                                            tr("Keychain identity", "Ключ из Keychain").to_owned()
                                        })
                                } else if h.identity.is_empty() {
                                    tr("OpenSSH default keys", "Ключи OpenSSH по умолчанию")
                                        .to_owned()
                                } else {
                                    tr("Private key file", "Файл закрытого ключа").to_owned()
                                }
                            }
                        };
                        reference::property(
                            ui,
                            tr("Authentication", "Аутентификация"),
                            &auth_label,
                            false,
                        );
                        if !h.identity.is_empty() && h.auth == AuthMethod::Key {
                            ui.monospace(&h.identity);
                        }
                        if !h.folder.is_empty() {
                            ui.add_space(6.);
                            reference::property(ui, tr("Folder", "Папка"), &h.folder, false);
                        }
                        if !h.tags.is_empty() {
                            ui.add_space(6.);
                            reference::property(
                                ui,
                                tr("Tags", "Метки"),
                                &h.tags.join("  ·  "),
                                false,
                            );
                        }
                        if !h.notes.is_empty() {
                            ui.add_space(6.);
                            reference::property(ui, tr("Notes", "Заметки"), &h.notes, false);
                        }
                        ui.add_space(10.);
                        ui.separator();
                        ui.add_space(6.);
                        ui.horizontal_wrapped(|ui| {
                            for (i, title) in [
                                (6, tr("Copy SSH command", "Копировать команду SSH")),
                                (8, tr("Keychain", "Ключи SSH")),
                                (9, tr("Port forwarding", "Проброс портов")),
                            ] {
                                if ui.button(title).clicked() {
                                    selected = Some((h.id, i));
                                }
                            }
                        });
                    });
                });
            } else if !rows.is_empty() {
                let cols = {
                    (ui.available_width() / if english { 312. } else { 382. })
                        .floor()
                        .clamp(1., 5.) as usize
                };
                let ink = design::Ink::of(ui);
                let height = 180.;
                let count = rows.len().div_ceil(cols);
                ui.spacing_mut().item_spacing.y = design::GAP;
                egui::ScrollArea::vertical()
                    .id_salt(("host-cards", &m.filter, m.compact))
                    .auto_shrink([false, true])
                    .max_height(ui.available_height().max(height))
                    .show_rows(ui, height, count, |ui, range| {
                        for n in range {
                            let row = &rows[n * cols..((n + 1) * cols).min(rows.len())];
                            ui.columns(cols, |columns| {
                                for (ui, &idx) in columns.iter_mut().zip(row) {
                                    let h = &m.list[idx];
                                    let online = connected.contains(&h.id);
                                    let rect = egui::Rect::from_min_size(
                                        ui.next_widget_position(),
                                        egui::vec2(ui.available_width(), height),
                                    );
                                    let hovered = ui.rect_contains_pointer(rect);
                                    let t = design::tween(
                                        ui,
                                        ui.scope_id().with(("host", h.id)),
                                        hovered,
                                    );
                                    design::card(ui)
                                        .fill(ink.surface.lerp_to_gamma(ink.control, t))
                                        .stroke(egui::Stroke::new(
                                            1.,
                                            ink.border.lerp_to_gamma(ink.muted, t),
                                        ))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.set_min_height(height - 26.);
                                            ui.spacing_mut().item_spacing.y = 5.;
                                            let r = ui
                                                .horizontal(|ui| {
                                                    let (tile, _) = ui.allocate_exact_size(
                                                        egui::vec2(34., 34.),
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().rect_filled(
                                                        tile,
                                                        9,
                                                        if online {
                                                            ink.selected
                                                        } else {
                                                            ink.control
                                                        },
                                                    );
                                                    chrome::glyph(
                                                        ui,
                                                        Ssh,
                                                        tile.center(),
                                                        if online { ink.accent } else { ink.muted },
                                                    );
                                                    ui.vertical(|ui| {
                                                        ui.spacing_mut().item_spacing.y = 1.;
                                                        let name = if h.name.is_empty() {
                                                            &h.host
                                                        } else {
                                                            &h.name
                                                        };
                                                        let r = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!(
                                                                    "{}{name}",
                                                                    if h.favorite {
                                                                        "★  "
                                                                    } else {
                                                                        ""
                                                                    }
                                                                ))
                                                                .size(16.)
                                                                .strong(),
                                                            )
                                                            .truncate()
                                                            .sense(Sense::click()),
                                                        );
                                                        let addr = if h.user.is_empty() {
                                                            h.host.clone()
                                                        } else {
                                                            format!("{}@{}", h.user, h.host)
                                                        };
                                                        ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!(
                                                                "{addr}:{}  ·  {}",
                                                                h.port,
                                                                match h.auth {
                                                                    AuthMethod::Password =>
                                                                        tr("Password", "Пароль"),
                                                                    AuthMethod::Agent =>
                                                                        "SSH Agent",
                                                                    AuthMethod::Key =>
                                                                        tr("Key", "Ключ"),
                                                                }
                                                            ))
                                                            .size(13.)
                                                            .color(ink.muted),
                                                        )
                                                        .truncate(),
                                                    );
                                                        r
                                                    })
                                                    .inner
                                                })
                                                .inner;
                                            if r.double_clicked() {
                                                selected = Some((h.id, 0));
                                            }
                                            r.context_menu(|ui| {
                                                for (i, label) in [
                                                    tr("Connect", "Подключить"),
                                                    tr("Edit", "Изменить"),
                                                    tr("Split right", "Разделить справа"),
                                                    tr("Duplicate", "Дублировать"),
                                                    tr("Delete…", "Удалить…"),
                                                    tr("Toggle favorite", "В избранное / убрать"),
                                                    tr(
                                                        "Copy SSH command",
                                                        "Копировать команду SSH",
                                                    ),
                                                    tr("Open SFTP", "Открыть SFTP"),
                                                    tr("Keychain", "Ключи SSH"),
                                                    tr("Port forwarding", "Проброс портов"),
                                                ]
                                                .iter()
                                                .enumerate()
                                                {
                                                    if ui.button(*label).clicked() {
                                                        selected = Some((h.id, i));
                                                        ui.close();
                                                    }
                                                }
                                            });
                                            if !m.compact {
                                                let meta = format!(
                                                    "{}   {}   {}",
                                                    if online {
                                                        tr("● Connected", "● Подключено")
                                                    } else {
                                                        tr("○ Offline", "○ Нет подключения")
                                                    },
                                                    h.folder,
                                                    h.tags.join("  ·  ")
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(meta)
                                                            .size(design::META)
                                                            .color(if online {
                                                                ink.accent
                                                            } else {
                                                                ink.muted
                                                            }),
                                                    )
                                                    .truncate(),
                                                );
                                            }
                                            ui.horizontal_wrapped(|ui| {
                                                for (i, label) in [
                                                    (0, tr("Connect", "Подключить")),
                                                    (1, tr("Edit", "Изменить")),
                                                    (2, tr("Split", "Разделить")),
                                                    (7, "SFTP"),
                                                ] {
                                                    if ui
                                                        .add(if i == 0 {
                                                            design::primary_button(ui, label)
                                                        } else {
                                                            egui::Button::new(label)
                                                        })
                                                        .clicked()
                                                    {
                                                        selected = Some((h.id, i));
                                                    }
                                                }
                                            });
                                        });
                                }
                            });
                        }
                    });
            }
            if let Some((id, i)) = selected {
                m.select(id);
                match i {
                    0 => launch = Some(Mode::Full),
                    2 => launch_split = Some(true),
                    3 => {
                        m.draft.id = 0;
                        m.draft.name.push_str(" copy");
                        m.saved_password = false;
                        m.saved_phrase = false;
                        m.editing = true;
                    }
                    4 => {
                        m.deleting = true;
                        m.editing = true;
                    }
                    5 => {
                        m.draft.favorite ^= true;
                        m.save()?;
                    }
                    6 => {
                        ui.ctx().copy_text(format!(
                            "ssh -p {} {}{}",
                            m.draft.port,
                            if m.draft.user.is_empty() {
                                String::new()
                            } else {
                                format!("{}@", m.draft.user)
                            },
                            m.draft.host
                        ));
                    }
                    7..=9 => {
                        if i == 7 {
                            self.extras.sftp_manager.choose(id)?;
                        }
                        self.execute(
                            match i {
                                7 => Sftp,
                                8 => Keys,
                                _ => Tunnels,
                            },
                            ui.ctx(),
                        )?;
                        return Ok(true);
                    }
                    _ => m.editing = true,
                }
            }
            if launch.is_none() && launch_split.is_none() {
                return Ok(false);
            }
        }
        if m.editing {
            if ui.button("← All hosts").clicked() {
                m.editing = false;
                m.deleting = false;
                return Ok(false);
            }
            ui.set_max_width(ui.available_width().min(800.));
            let height = (ui.available_height() - 170.).max(200.);
            egui::ScrollArea::vertical()
                .id_salt("ssh-editor")
                .max_height(height)
                .show(ui, |ui| {
                    reference::panel(ui, false).show(ui, |ui| {
                        ui.set_width(ui.available_width().min(720.));
                        m.editor(ui);
                    });
                });
            ui.separator();
        }
        let mut export = false;
        let mut disconnect = false;
        let mut retry = false;
        let mut test = false;
        ui.horizontal_wrapped(|ui| {
            save = ui.add(reference::primary_ui(ui, "Save host")).clicked();
            if ui.button("Connect (new tab)").clicked() {
                launch = Some(Mode::Full);
            }
            if ui.button("Split right").clicked() {
                launch_split = Some(true);
            }
            if ui.button("Split down").clicked() {
                launch_split = Some(false);
            }
            if ui.button("Test connection").clicked() {
                test = true;
            }
            if ui
                .add_enabled(m.probe.is_none(), egui::Button::new("Verify host key…"))
                .clicked()
            {
                let c = m.draft.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                m.probe = Some(rx);
                m.message = "Reading server identity…".into();
                std::thread::spawn(move || {
                    let _ = tx.send(ssh::ServerKey::read(&c));
                });
            }
            if m.draft.has_tunnels() {
                if ui.button("Tunnels only").clicked() {
                    launch = Some(Mode::Tunnel);
                }
                if ui.button("Shell only").clicked() {
                    launch = Some(Mode::Shell);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if m.draft.socks.is_some() && ui.button("Save and export PAC").clicked() {
                export = true;
            }
            if m.draft.id != 0 && ui.button("Delete…").clicked() {
                m.deleting = true;
            }
            if let Some((id, _, running)) = active {
                if id == m.draft.id {
                    if running {
                        disconnect = ui.button("Disconnect pane").clicked();
                    } else {
                        retry = ui.button("Reconnect pane").clicked();
                    }
                }
            }
        });
        if !m.fingerprints.is_empty() {
            ui.small(format!("Known-host fingerprint: {}", m.fingerprints));
        } else if !m.draft.host.is_empty() {
            ui.small("Use Verify host key before the first automatic login. Compare the fingerprint with a trusted source.");
        }
        if m.deleting {
            let choice = confirm(
                ui.ctx(),
                ("host", m.draft.id),
                "Delete host?",
                "The host and its stored credentials will be removed.",
                "Delete host",
            );
            if choice.is_some() {
                m.deleting = false;
            }
            if choice == Some(true) {
                let id = m.draft.id;
                ensure!(
                    !self
                        .tabs
                        .iter()
                        .chain(self.extras.spaces.others.iter().flat_map(|s| &s.tabs))
                        .flat_map(|t| &t.panes)
                        .any(
                            |p| matches!(p.profile, Profile::Ssh { id: pid, .. } if id == pid)
                                && p.process_status.is_none()
                        ),
                    "Disconnect active panes of this host first"
                );
                let mut list = ssh::load()?;
                list.retain(|p| p.id != id);
                ssh::save(&list)?;
                let _ = crate::vault::delete_secret(&format!("ssh-password:{id}"));
                let _ = crate::vault::delete_secret(&format!("ssh-passphrase:{id}"));
                *m = Manager::load(None)?;
                logging::activity(&activity, "host", "delete", &id.to_string());
            }
        }
        if m.editing
            && (save || launch.is_some() || launch_split.is_some() || export || retry || test)
        {
            if let Err(e) = m.save() {
                m.message = format!("{e:#}");
                ui.colored_label(Color32::LIGHT_RED, &m.message);
                return Ok(false);
            } else {
                logging::activity(&activity, "host", "save", &m.draft.name);
            }
        }
        if test && m.test.is_none() {
            let c = ssh::find(m.draft.id)?;
            let (tx, rx) = std::sync::mpsc::channel();
            m.test = Some(rx);
            m.message = "Testing…".into();
            std::thread::spawn(move || {
                let _ = tx.send(match ssh::run_ssh_command(&c, Some("true")) {
                    Ok(_) => "Connection successful".into(),
                    Err(e) => format!("Connection failed: {e:#}"),
                });
            });
        }
        if export {
            match m.draft.export() {
                Ok(path) => {
                    ui.ctx().copy_text(path.display().to_string());
                    m.message = format!("PAC path copied · {}", path.display());
                }
                Err(e) => m.message = format!("{e:#}"),
            }
        }
        if !m.message.is_empty() {
            ui.label(&m.message);
        }
        if disconnect || retry {
            let (id, mode, _) = active.unwrap();
            self.stop_live();
            let old = self.tab().pane();
            let profile = Profile::Ssh { id, mode };
            let mut pane = if retry {
                Pane::open(ui.ctx(), old.id, profile, old.origin.clone(), "")?
            } else {
                Pane::offline(
                    ui.ctx(),
                    old.id,
                    profile,
                    old.origin.clone(),
                    "SSH disconnected".into(),
                )
            };
            pane.name = old.name.clone();
            pane.font_size = old.font_size;
            old.backend.terminate()?;
            *old = pane;
            return Ok(true);
        }
        if let Some(mode) = launch {
            let c = &m.draft;
            let cwd = std::env::current_dir()?;
            let profile = Profile::Ssh { id: c.id, mode };
            let mut pane = Pane::open(ui.ctx(), self.serial + 1, profile.clone(), cwd, "")?;
            pane.name = if mode == Mode::Tunnel {
                format!("{} · tunnel", c.name)
            } else {
                c.name.clone()
            };
            self.serial += 1;
            if let Some(host) = ssh::load()?.iter().map(|x| x.id).find(|&x| x == c.id) {
                let _ = host;
            }
            let mut all = ssh::load()?;
            if let Some(h) = all.iter_mut().find(|h| h.id == c.id) {
                h.last_used = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let _ = ssh::save(&all);
            }
            self.current = self.tabs.len();
            self.tabs.push(Tab::new(pane));
            self.reveal = true;
            logging::activity(
                &activity,
                "ssh",
                "connect",
                &format!("{} mode={:?}", c.name, mode),
            );
            logging::system(
                "INFO",
                "ssh",
                "ssh.connect",
                &format!("host={} mode={:?}", c.host, mode),
            );
            return Ok(true);
        }
        if let Some(horizontal) = launch_split {
            let c = &m.draft;
            let cwd = std::env::current_dir()?;
            let profile = Profile::Ssh {
                id: c.id,
                mode: Mode::Full,
            };
            let id = self.serial + 1;
            let mut pane = Pane::open(ui.ctx(), id, profile, cwd, "")?;
            pane.name = c.name.clone();
            self.serial = id;
            let current = self.current.min(self.tabs.len() - 1);
            let tab = &mut self.tabs[current];
            let old = tab.pane().id;
            tab.tree.split(old, id, horizontal);
            tab.active = tab.panes.len();
            tab.panes.push(pane);
            self.reveal = true;
            logging::activity(&activity, "ssh", "connect.split", &c.name);
            return Ok(true);
        }
        Ok(false)
    }
}
