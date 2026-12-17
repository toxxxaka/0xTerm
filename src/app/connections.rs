use super::*;
use crate::logging;
use crate::ssh::{self, AuthMethod, Connection, Direction, Forward, Mode};
use anyhow::{ensure, Context};

#[derive(Default)]
pub(super) struct Manager {
    list: Vec<Connection>,
    draft: Connection,
    deleting: bool,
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
        let mut draft = list
            .iter()
            .find(|c| Some(c.id) == selected)
            .or_else(|| list.first())
            .cloned()
            .unwrap_or_default();
        if draft.id != 0 {
            if let Ok(full) = ssh::find(draft.id) {
                draft.password = full.password;
                draft.passphrase = full.passphrase;
            }
        }
        let tags_text = draft.tags.join(", ");
        Ok(Self {
            list,
            draft,
            tags_text,
            ..Default::default()
        })
    }
    fn select(&mut self, id: u64) {
        if let Ok(full) = ssh::find(id) {
            self.draft = full;
        } else if let Some(c) = self.list.iter().find(|c| c.id == id) {
            self.draft = c.clone();
        }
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
            *entry = c.clone();
        }
        ssh::store_secrets(&c)?;
        ssh::save(&list)?;
        self.draft = c;
        self.list = list;
        self.deleting = false;
        self.message = "Saved (credentials stored separately in local vault)".into();
        Ok(())
    }
    fn editor(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ New host").clicked() {
                self.draft = Connection::default();
                self.tags_text.clear();
                self.deleting = false;
                self.message.clear();
                self.fingerprints.clear();
            }
            if ui.button("Duplicate").clicked() {
                let mut copy = self.draft.clone();
                copy.id = 0;
                copy.name.push_str(" copy");
                copy.password.clear();
                copy.passphrase.clear();
                self.draft = copy;
                self.message.clear();
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search hosts, tags, folders…")
                    .desired_width(190.),
            );
        });
        let q = self.search.to_lowercase();
        let mut list: Vec<&Connection> = self
            .list
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.host.to_lowercase().contains(&q)
                    || c.folder.to_lowercase().contains(&q)
                    || c.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .collect();
        list.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then_with(|| b.last_used.cmp(&a.last_used))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let choices: Vec<(u64, String)> = list
            .iter()
            .map(|c| {
                (
                    c.id,
                    format!(
                        "{}{} {}",
                        if c.favorite { "★ " } else { "" },
                        c.name,
                        if c.folder.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", c.folder)
                        }
                    ),
                )
            })
            .collect();
        egui::ScrollArea::horizontal()
            .id_salt("host-list")
            .max_height(34.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (id, label) in choices {
                        if ui.selectable_label(self.draft.id == id, label).clicked() {
                            self.select(id);
                        }
                    }
                });
            });
        ui.separator();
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
                ui.label("Identity file");
                ui.add(
                    egui::TextEdit::singleline(&mut c.identity)
                        .hint_text("C:\\Users\\me\\.ssh\\id_ed25519 or ~/.ssh/id_ed25519")
                        .desired_width(300.),
                );
                ui.end_row();
                ui.label("Password");
                ui.add(
                    egui::TextEdit::singleline(&mut c.password)
                        .password(true)
                        .desired_width(300.),
                );
                ui.end_row();
                ui.label("Key passphrase");
                ui.add(
                    egui::TextEdit::singleline(&mut c.passphrase)
                        .password(true)
                        .desired_width(300.),
                );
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
        let current = self.tab().pane();
        let active = if let Profile::Ssh { id, mode } = current.profile {
            Some((id, mode, current.process_status.is_none()))
        } else {
            None
        };
        let activity = self.extras.prefs.activity.clone();
        let m = &mut self.extras.ssh;
        let height = (ui.ctx().content_rect().height() - 255.).clamp(100., 430.);
        egui::ScrollArea::vertical()
            .id_salt("ssh-editor")
            .max_height(height)
            .show(ui, |ui| m.editor(ui));
        ui.separator();
        let mut launch = None;
        let mut launch_split: Option<bool> = None;
        let mut save = false;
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
            ui.small("Known-host fingerprint: not found in local known_hosts (OpenSSH will ask/verify on connect).");
        }
        if m.deleting {
            ui.label(
                "Delete host? Saved panes will lose autoconnect; stored credentials are removed.",
            );
            let mut confirm = false;
            ui.horizontal(|ui| {
                confirm = ui.button("Delete host").clicked();
                if ui.button("Cancel").clicked() {
                    m.deleting = false;
                }
            });
            if confirm {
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
        if save || launch.is_some() || launch_split.is_some() || export || retry {
            if let Err(e) = m.save() {
                m.message = format!("{e:#}");
            } else {
                logging::activity(&activity, "host", "save", &m.draft.name);
            }
        }
        if test {
            let c = m.draft.clone();
            match ssh::run_ssh_command(&c, Some("true")) {
                Ok(_) => {
                    m.message = format!("Connection test OK · {}@{}:{}", c.user, c.host, c.port)
                }
                Err(e) => m.message = format!("Connection test failed: {e:#}"),
            }
            logging::system(
                if m.message.starts_with("Connection test OK") {
                    "INFO"
                } else {
                    "WARN"
                },
                "ssh",
                "ssh.test",
                &m.message,
            );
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
