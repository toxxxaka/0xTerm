use super::*;
use crate::logging;
use crate::ssh::{self, AuthMethod, Connection, Direction, Forward, Mode};
use anyhow::{ensure, Context};

#[derive(Default)]
pub(super) struct Manager {
    list: Vec<Connection>,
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
            draft,
            tags_text,
            ..Default::default()
        })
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
            if entry.identity != c.identity {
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
                ui.label("Auth method");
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
                    ui.label("Identity file");
                    ui.add(
                        egui::TextEdit::singleline(&mut c.identity)
                            .hint_text("Absolute path or ~/.ssh/id_ed25519")
                            .desired_width(300.),
                    );
                    ui.end_row();
                    ui.label("Keychain");
                    egui::ComboBox::from_id_salt("host-key")
                        .selected_text("Choose an identity…")
                        .show_ui(ui, |ui| {
                            for k in crate::sshkeys::load().unwrap_or_default() {
                                if !k.private_path.is_empty() {
                                    ui.selectable_value(&mut c.identity, k.private_path, k.name);
                                }
                            }
                        });
                    ui.end_row();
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
                ui.label("Authentication");
                ui.small(match c.auth {
                    AuthMethod::Password => "Password or keyboard-interactive only",
                    AuthMethod::Agent => "SSH agent only",
                    AuthMethod::Key if c.identity.is_empty() => {
                        "OpenSSH defaults · interactive fallback"
                    }
                    _ => "Selected identity · no password fallback",
                });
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
        if !m.editing {
            let mut selected = None;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::Button::new("+ New host").fill(ui.visuals().selection.bg_fill))
                    .clicked()
                {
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
                ui.add(
                    egui::TextEdit::singleline(&mut m.search)
                        .hint_text("Search hosts, tags or folders")
                        .desired_width(210.),
                );
                ui.selectable_value(&mut m.compact, false, "Cards");
                ui.selectable_value(&mut m.compact, true, "List");
                ui.toggle_value(&mut m.favorites, "★ Favorites");
                ui.toggle_value(&mut m.recent, "Recent first");
            });
            let folders = m
                .list
                .iter()
                .filter(|h| !h.folder.is_empty())
                .map(|h| &h.folder)
                .collect::<std::collections::BTreeSet<_>>();
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut m.folder, String::new(), "All folders");
                for f in folders {
                    ui.selectable_value(&mut m.folder, f.clone(), f);
                }
            });
            if !m.message.is_empty() {
                ui.label(&m.message);
            }
            ui.add_space(10.);
            let q = m.search.to_lowercase();
            let mut rows: Vec<_> = m
                .list
                .iter()
                .filter(|c| {
                    (!m.favorites || c.favorite)
                        && (m.folder.is_empty() || m.folder == c.folder)
                        && format!(
                            "{} {} {} {} {}",
                            c.name,
                            c.user,
                            c.host,
                            c.tags.join(" "),
                            c.folder
                        )
                        .to_lowercase()
                        .contains(&q)
                })
                .collect();
            rows.sort_by_key(|h| {
                (
                    !h.favorite,
                    std::cmp::Reverse(if m.recent { h.last_used } else { 0 }),
                    h.name.to_lowercase(),
                )
            });
            if rows.is_empty() {
                ui.heading(if m.list.is_empty() {
                    "No saved hosts"
                } else {
                    "No matches"
                });
                ui.label(
                    "Create a host to launch SSH sessions, browse files and configure tunnels.",
                );
            }
            let cols = if m.compact {
                1
            } else {
                (ui.available_width() / 300.).floor().clamp(1., 5.) as usize
            };
            for row in rows.chunks(cols) {
                ui.columns(cols, |columns| {
                    for (ui, h) in columns.iter_mut().zip(row) {
                        egui::Frame::group(ui.style())
                            .fill(ui.visuals().faint_bg_color)
                            .inner_margin(12)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{} {}",
                                            if h.favorite { "★" } else { "›" },
                                            h.name
                                        ))
                                        .size(17.)
                                        .strong(),
                                    )
                                    .truncate()
                                    .sense(egui::Sense::click()),
                                );
                                if r.double_clicked() {
                                    selected = Some((h.id, 0));
                                }
                                r.context_menu(|ui| {
                                    for (i, label) in [
                                        "Connect",
                                        "Edit",
                                        "Split right",
                                        "Duplicate",
                                        "Delete…",
                                        "Toggle favorite",
                                        "Copy SSH command",
                                        "Open SFTP",
                                        "Keychain",
                                        "Port forwarding",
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
                                ui.add(
                                    egui::Label::new(format!(
                                        "{}@{}:{}  ·  {:?}",
                                        h.user, h.host, h.port, h.auth
                                    ))
                                    .truncate(),
                                );
                                if !m.compact {
                                    ui.small(format!(
                                        "{}  {}  {}",
                                        if connected.contains(&h.id) {
                                            "● Connected"
                                        } else {
                                            ""
                                        },
                                        h.folder,
                                        h.tags.join(" · ")
                                    ));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for (i, label) in
                                        [(0, "Connect"), (1, "Edit"), (2, "Split"), (7, "SFTP")]
                                    {
                                        if ui.button(label).clicked() {
                                            selected = Some((h.id, i));
                                        }
                                    }
                                });
                            });
                    }
                });
                ui.add_space(6.);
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
            let height = (ui.available_height() - 170.).max(200.);
            egui::ScrollArea::vertical()
                .id_salt("ssh-editor")
                .max_height(height)
                .show(ui, |ui| m.editor(ui));
            ui.separator();
        }
        let mut export = false;
        let mut disconnect = false;
        let mut retry = false;
        let mut test = false;
        ui.horizontal_wrapped(|ui| {
            save = ui.button("Save host").clicked();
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
