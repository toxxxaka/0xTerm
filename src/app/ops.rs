//! v1.0.3 workspace managers integrated into the native UI.
use super::*;
use crate::snippets::{self, Snippet};
use crate::sshkeys::{self, KeyRecord};
use crate::tunnels::{self, TunnelKind, TunnelRule};
use anyhow::ensure;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct SnippetsUi {
    pub loaded: bool,
    list: Vec<Snippet>,
    editing: Option<Snippet>,
    edit_tags: String,
    search: String,
    folder: String,
    tag: String,
    favorites: bool,
    recent: bool,
    import_path: String,
    export_path: String,
    message: String,
    pending: Option<SnippetPending>,
    confirm_delete: Option<u64>,
}
struct SnippetPending {
    command: String,
    action: SnippetAction,
    vars: Vec<String>,
    values: BTreeMap<String, String>,
    stage: PendingStage,
}
#[derive(Clone, Copy, PartialEq)]
enum SnippetAction {
    Copy,
    Insert,
    Run,
}
#[derive(Clone, Copy, PartialEq)]
enum PendingStage {
    Variables,
    ConfirmRun,
}

#[derive(Default)]
pub(super) struct KeysUi {
    loaded: bool,
    list: Vec<KeyRecord>,
    name: String,
    private_path: String,
    folder: String,
    passphrase: String,
    message: String,
    result: String,
    host_choice: Option<u64>,
    deploy_key: Option<u64>,
    delete_id: Option<u64>,
    export_public_path: String,
    export_private_path: String,
    confirm_private_export: bool,
}
#[derive(Default)]
pub(super) struct TunnelsUi {
    loaded: bool,
    list: Vec<TunnelRule>,
    draft: TunnelRule,
    editing: bool,
    message: String,
    error: String,
    running: BTreeMap<u64, RunningTunnel>,
}
struct RunningTunnel {
    task_id: u64,
    started: Instant,
    retry_at: Option<Instant>,
    attempts: u32,
    last_error: Option<String>,
    wanted: bool,
}
#[derive(Default)]
pub(super) struct LogsUi {
    tab: u8,
    search: String,
    severity: String,
    component: String,
    selected: Option<usize>,
    message: String,
    report: String,
    export_path: String,
    clear_confirm: bool,
}

impl TerminalApp {
    pub(super) fn snippets_ui(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.snippets.loaded {
            match snippets::load() {
                Ok(list) => {
                    self.extras.snippets.list = list;
                    self.extras.snippets.loaded = true;
                }
                Err(e) => {
                    self.extras.snippets.loaded = true;
                    self.extras.snippets.message = format!("Could not load snippets.json: {e:#}");
                }
            }
        }
        let s = &mut self.extras.snippets;
        let mut execute: Option<(String, SnippetAction, bool)> = None;
        let mut save_list = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Snippets");
            if ui
                .button("+ New")
                .on_hover_text("Create a snippet")
                .clicked()
            {
                s.editing = Some(Snippet {
                    id: snippets::new_id(&s.list),
                    ..Default::default()
                });
                s.edit_tags.clear();
                s.message.clear();
            }
            if ui.button("Close panel").clicked() {
                s.editing = None;
                self.extras.snippets_open = false;
            }
        });
        if !self.extras.snippets_open {
            return Ok(());
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut s.search)
                    .hint_text("Search snippets, tags, commands…")
                    .desired_width(ui.available_width().min(180.)),
            );
            ui.toggle_value(&mut s.favorites, "★");
            ui.toggle_value(&mut s.recent, "Recent");
        });
        let mut folders: Vec<String> = s
            .list
            .iter()
            .map(|x| x.folder.clone())
            .filter(|f| !f.is_empty())
            .collect();
        folders.sort();
        folders.dedup();
        if !folders.is_empty() {
            egui::ScrollArea::horizontal()
                .id_salt("snippet-folders")
                .max_height(24.)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.folder, String::new(), "All folders");
                        for f in folders {
                            ui.selectable_value(&mut s.folder, f.clone(), f);
                        }
                    });
                });
        }
        ui.separator();
        let mut back = false;
        let mut editing = s.editing.take();
        if let Some(e) = editing.as_mut() {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Editor");
                if ui.button("← Back").clicked() {
                    back = true;
                }
            });
            if !back {
                egui::Grid::new("snippet-edit-grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Name");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.name)
                                .desired_width(ui.available_width().max(120.)),
                        );
                        ui.end_row();
                        ui.label("Description");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.description)
                                .desired_width(ui.available_width().max(120.)),
                        );
                        ui.end_row();
                        ui.label("Folder");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.folder)
                                .hint_text("Prod/Linux")
                                .desired_width(ui.available_width().max(120.)),
                        );
                        ui.end_row();
                        ui.label("Tags");
                        ui.add(
                            egui::TextEdit::singleline(&mut s.edit_tags)
                                .hint_text("ops, disk, sudo")
                                .desired_width(ui.available_width().max(120.)),
                        );
                        ui.end_row();
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut e.favorite, "Favorite");
                    ui.checkbox(&mut e.pinned, "Pinned");
                });
                ui.label("Command (supports {{variable}} / ${variable})");
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                    shell_layouter(ui, buf.as_str(), wrap)
                };
                egui::ScrollArea::vertical()
                    .id_salt("snippet-editor-scroll")
                    .max_height((ui.available_height() - 92.).max(120.))
                    .show(ui, |ui| {
                        let vars = snippets::variables(&e.command);
                        ui.add(
                            egui::TextEdit::multiline(&mut e.command)
                                .code_editor()
                                .desired_rows(8)
                                .desired_width(f32::INFINITY)
                                .layouter(&mut layouter),
                        );
                        if !vars.is_empty() {
                            ui.small(format!("Variables: {}", vars.join(", ")));
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save").clicked() {
                        e.tags = snippets::parse_tags(&s.edit_tags);
                        match e.validate() {
                            Ok(()) => {
                                e.updated = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                if let Some(pos) = s.list.iter().position(|x| x.id == e.id) {
                                    s.list[pos] = e.clone();
                                } else {
                                    s.list.push(e.clone());
                                }
                                save_list = true;
                                s.message = "Snippet saved".into();
                            }
                            Err(err) => s.message = format!("Validation failed: {err}"),
                        }
                    }
                    if ui.button("Copy").clicked() {
                        execute = Some((e.command.clone(), SnippetAction::Copy, false));
                    }
                    if ui.button("Insert").clicked() {
                        execute = Some((e.command.clone(), SnippetAction::Insert, false));
                    }
                    if ui.button("Run").clicked() {
                        execute = Some((e.command.clone(), SnippetAction::Run, false));
                    }
                });
                ui.collapsing("Import / Export", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut s.export_path)
                            .hint_text("Export JSON path")
                            .desired_width(ui.available_width()),
                    );
                    if ui.button("Export JSON").clicked() && !s.export_path.trim().is_empty() {
                        match snippets::export_json(
                            &s.list,
                            std::path::Path::new(s.export_path.trim()),
                        ) {
                            Ok(()) => s.message = format!("Exported {}", s.export_path.trim()),
                            Err(e) => s.message = format!("Export failed: {e}"),
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut s.import_path)
                            .hint_text("Import JSON path")
                            .desired_width(ui.available_width()),
                    );
                    if ui.button("Import JSON").clicked() && !s.import_path.trim().is_empty() {
                        match snippets::import_json(std::path::Path::new(s.import_path.trim())) {
                            Ok((list, n)) => {
                                s.list = list;
                                s.message = format!("Imported {n} snippets");
                            }
                            Err(e) => s.message = format!("Import failed: {e}"),
                        }
                    }
                });
            }
        } else {
            let idx =
                snippets::sorted_view(&s.list, &s.search, &s.folder, &s.tag, s.favorites, s.recent);
            if s.list.is_empty() {
                ui.add_space(18.);
                ui.vertical_centered(|ui| {
                    ui.label("No snippets yet");
                    ui.small("Create reusable commands with folders, tags and variables.");
                    if ui.button("+ Create snippet").clicked() {
                        s.editing = Some(Snippet {
                            id: snippets::new_id(&s.list),
                            ..Default::default()
                        });
                        s.edit_tags.clear();
                        s.message.clear();
                    }
                });
            } else {
                ui.small(format!("{} of {} snippets", idx.len(), s.list.len()));
                egui::ScrollArea::vertical()
                    .id_salt("snippet-panel-list")
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - 58.).max(120.))
                    .show(ui, |ui| {
                        for i in idx {
                            let item = s.list[i].clone();
                            ui.push_id(item.id, |ui| {
                                egui::Frame::NONE
                                    .fill(colors::BACKGROUND)
                                    .corner_radius(6)
                                    .inner_margin(6)
                                    .show(ui, |ui| {
                                        let label = format!(
                                            "{}{}{}",
                                            if item.pinned { "📌 " } else { "" },
                                            if item.favorite { "★ " } else { "" },
                                            item.name
                                        );
                                        if ui
                                            .selectable_label(false, label)
                                            .on_hover_text(format!(
                                                "{}\n{}",
                                                item.description, item.command
                                            ))
                                            .clicked()
                                        {
                                            s.editing = Some(item.clone());
                                            s.edit_tags = item.tags.join(", ");
                                            s.message.clear();
                                        }
                                        if !item.description.is_empty() {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&item.description).small(),
                                                )
                                                .truncate(),
                                            );
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.small_button("Copy").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Copy,
                                                    false,
                                                ));
                                            }
                                            if ui.small_button("Insert").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Insert,
                                                    false,
                                                ));
                                            }
                                            if ui.small_button("Run").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Run,
                                                    false,
                                                ));
                                            }
                                        });
                                        ui.response().context_menu(|ui| {
                                            if ui.button("Edit").clicked() {
                                                s.editing = Some(item.clone());
                                                s.edit_tags = item.tags.join(", ");
                                                ui.close();
                                            }
                                            if ui.button("Copy").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Copy,
                                                    false,
                                                ));
                                                ui.close();
                                            }
                                            if ui.button("Insert").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Insert,
                                                    false,
                                                ));
                                                ui.close();
                                            }
                                            if ui.button("Run").clicked() {
                                                execute = Some((
                                                    item.command.clone(),
                                                    SnippetAction::Run,
                                                    false,
                                                ));
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Duplicate").clicked() {
                                                let mut copy = item.clone();
                                                copy.id = snippets::new_id(&s.list);
                                                copy.name.push_str(" copy");
                                                copy.pinned = false;
                                                s.list.push(copy);
                                                save_list = true;
                                                ui.close();
                                            }
                                            if ui.button("Delete").clicked() {
                                                s.confirm_delete = Some(item.id);
                                                ui.close();
                                            }
                                        });
                                    });
                            });
                            ui.add_space(4.);
                        }
                    });
            }
            if let Some(id) = s.confirm_delete {
                ui.separator();
                ui.colored_label(Color32::LIGHT_RED, "Delete this snippet permanently?");
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        s.list.retain(|x| x.id != id);
                        s.confirm_delete = None;
                        save_list = true;
                    }
                    if ui.button("Cancel").clicked() {
                        s.confirm_delete = None;
                    }
                });
            }
            ui.collapsing("Import / Export", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut s.export_path)
                        .hint_text("Export JSON path")
                        .desired_width(ui.available_width()),
                );
                if ui.button("Export JSON").clicked() && !s.export_path.trim().is_empty() {
                    match snippets::export_json(&s.list, std::path::Path::new(s.export_path.trim()))
                    {
                        Ok(()) => s.message = format!("Exported {}", s.export_path.trim()),
                        Err(e) => s.message = format!("Export failed: {e}"),
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut s.import_path)
                        .hint_text("Import JSON path")
                        .desired_width(ui.available_width()),
                );
                if ui.button("Import JSON").clicked() && !s.import_path.trim().is_empty() {
                    match snippets::import_json(std::path::Path::new(s.import_path.trim())) {
                        Ok((list, n)) => {
                            s.list = list;
                            s.message = format!("Imported {n} snippets");
                        }
                        Err(e) => s.message = format!("Import failed: {e}"),
                    }
                }
            });
        }
        if back {
            s.editing = None;
            s.message.clear();
        } else if let Some(e) = editing {
            if !s.editing.as_ref().is_some_and(|x| x.id == e.id) {
                s.editing = Some(e);
            }
        }

        if !s.message.is_empty() {
            ui.add(egui::Label::new(RichText::new(&s.message).small()).wrap());
        }
        if let Some((command, action, _)) = execute {
            let vars = snippets::variables(&command);
            if vars.is_empty() {
                perform_snippet(ui.ctx(), &mut self.tabs, self.current, &command, action);
                s.message = match action {
                    SnippetAction::Copy => "Copied to clipboard",
                    SnippetAction::Insert => "Inserted into terminal",
                    SnippetAction::Run => "Executed in terminal",
                }
                .into();
                crate::logging::activity(
                    &self.extras.prefs.activity,
                    "snippet",
                    "use",
                    command.chars().take(60).collect::<String>().as_str(),
                );
            } else {
                s.pending = Some(SnippetPending {
                    command,
                    action,
                    vars,
                    values: BTreeMap::new(),
                    stage: PendingStage::Variables,
                });
            }
        }
        if save_list {
            snippets::save(&s.list)?;
        }
        let ctx = ui.ctx().clone();
        self.snippet_pending_dialog(&ctx)
    }
    fn snippet_pending_dialog(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(mut pending) = self.extras.snippets.pending.take() else {
            return Ok(());
        };
        let mut close = false;
        let mut proceed = false;
        let title = if pending.stage == PendingStage::Variables {
            "Snippet variables"
        } else {
            "Confirm snippet execution"
        };
        egui::Modal::new(egui::Id::unique("snippet-pending")).show(ctx, |ui| {
            ui.set_width(480.);
            ui.heading(title);
            if pending.stage == PendingStage::Variables {
                egui::Grid::new("snippet-vars").num_columns(2).show(ui, |ui| {
                    for name in pending.vars.clone() {
                        ui.label(&name);
                        let mut val = pending.values.get(&name).cloned().unwrap_or_default();
                        if ui.add(egui::TextEdit::singleline(&mut val).desired_width(300.)).changed() {
                            pending.values.insert(name.clone(), val);
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Next").clicked() { proceed = true; }
                    if ui.button("Cancel").clicked() { close = true; }
                });
            } else {
                let filled = snippets::fill(&pending.command, &pending.values);
                ui.label(format!("Execute in the active terminal?\n\n{}", filled));
                ui.small("Multiline commands can run multiple operations. Confirm only if you trust this snippet.");
                ui.horizontal(|ui| {
                    if ui.button("Execute now").clicked() { proceed = true; }
                    if ui.button("Cancel").clicked() { close = true; }
                });
            }
        });
        if close {
            return Ok(());
        }
        if proceed {
            if pending.stage == PendingStage::Variables {
                let filled = snippets::fill(&pending.command, &pending.values);
                if pending.action == SnippetAction::Run
                    && (self.extras.prefs.appearance.snippet_confirm || filled.contains('\n'))
                {
                    pending.stage = PendingStage::ConfirmRun;
                    self.extras.snippets.pending = Some(pending);
                } else {
                    self.run_snippet_action(ctx, &filled, pending.action, false)?;
                    self.record_activity(
                        "snippet",
                        "run-or-insert",
                        &pending.command.chars().take(60).collect::<String>(),
                    );
                }
            } else {
                let filled = snippets::fill(&pending.command, &pending.values);
                self.run_snippet_action(ctx, &filled, pending.action, false)?;
                self.record_activity(
                    "snippet",
                    "run",
                    &pending.command.chars().take(60).collect::<String>(),
                );
            }
        } else {
            self.extras.snippets.pending = Some(pending);
        }
        Ok(())
    }
    fn run_snippet_action(
        &mut self,
        ctx: &egui::Context,
        command: &str,
        action: SnippetAction,
        _confirmed: bool,
    ) -> Result<()> {
        match action {
            SnippetAction::Copy => {
                ctx.copy_text(command.to_string());
                self.extras.snippets.message = "Copied to clipboard".into();
            }
            SnippetAction::Insert => {
                self.tab().pane().snippet_input(command, false);
                self.extras.snippets.message = "Inserted into terminal".into();
            }
            SnippetAction::Run => {
                self.tab().pane().snippet_input(command, true);
                self.extras.snippets.message = "Executed in terminal".into();
            }
        }
        Ok(())
    }
    fn record_activity(&self, category: &str, action: &str, detail: &str) {
        crate::logging::activity(&self.extras.prefs.activity, category, action, detail);
    }
}
fn shell_layouter(ui: &Ui, text: &str, wrap: f32) -> std::sync::Arc<egui::Galley> {
    use egui::text::{LayoutJob, TextFormat};
    let font = egui::FontId::monospace(13.);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let colors = [
        Color32::from_rgb(97, 222, 193),
        Color32::from_rgb(224, 192, 122),
        Color32::from_rgb(147, 199, 143),
        Color32::from_rgb(198, 120, 221),
        Color32::from_rgb(107, 125, 145),
    ];
    for (li, line) in text.split_inclusive('\n').enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let comment = trimmed.starts_with('#');
        let mut push = |s: &str, color: Color32| {
            if s.is_empty() {
                return;
            }
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    ..Default::default()
                },
            );
        };
        if indent > 0 {
            push(&line[..indent], colors[4]);
        }
        let body = &line[indent..];
        if comment {
            push(body, colors[4]);
            continue;
        }
        let mut rest = body;
        let mut first = li == 0 || true;
        while let Some(pos) = rest.find([' ', '\t']) {
            let word = &rest[..pos];
            let sep = &rest[pos..pos + 1.min(rest.len() - pos)];
            let color = if first && !word.is_empty() && !word.starts_with('-') {
                colors[0]
            } else if word.starts_with('-') {
                colors[1]
            } else if word.contains("{{") || word.contains("${") {
                colors[3]
            } else if word.contains('=') || word.starts_with('"') || word.starts_with('\'') {
                colors[2]
            } else {
                Color32::from_rgb(216, 222, 233)
            };
            push(word, color);
            push(sep, colors[4]);
            first = false;
            rest = &rest[pos + 1.min(rest.len() - pos)..];
        }
        if !rest.is_empty() {
            let color = if rest.starts_with('-') {
                colors[1]
            } else if rest.contains("{{") || rest.contains("${") {
                colors[3]
            } else if rest.starts_with('#') {
                colors[4]
            } else {
                Color32::from_rgb(216, 222, 233)
            };
            push(rest, color);
        }
    }
    ui.painter().fonts_mut(|f| f.layout_job(job))
}

impl TerminalApp {
    pub(super) fn keys_ui(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.keys.loaded {
            self.extras.keys.list = sshkeys::load()?;
            self.extras.keys.loaded = true;
        }
        let hosts = crate::ssh::load().unwrap_or_default();
        let k = &mut self.extras.keys;
        let mut action: Option<(u8, u64)> = None; // 0 copy pub, 1 export pub, 2 export priv, 3 delete, 4 deploy
        ui.horizontal_wrapped(|ui| {
            ui.strong("SSH Keys");
            ui.small("OpenSSH keys; passphrases stored via user vault (Windows DPAPI).");
        });
        let width = ui.available_width();
        let list_w = (width * 0.42).clamp(220., 330.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_min_width(list_w);
                egui::ScrollArea::vertical().id_salt("keys-list").max_height(360.).show(ui, |ui| {
                    for rec in &k.list {
                        let selected = k.editing_id() == Some(rec.id);
                        let resp = ui.selectable_label(selected, format!("{} {} [{}]", if rec.favorite { "★" } else { "•" }, rec.name, rec.key_type));
                        if resp.clicked() {
                            k.private_path = rec.private_path.clone();
                            k.name = rec.name.clone();
                            k.folder = rec.folder.clone();
                            k.name = rec.name.clone();
                            k.passphrase.clear();
                            k.message = format!("Fingerprint: {}\nPublic key: {}", rec.fingerprint, rec.public_key().unwrap_or_default());
                            k.result = format!("Associated hosts: {}", sshkeys::associated_hosts(rec).join(", "));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Copy public key").clicked() { action = Some((0, rec.id)); ui.close(); }
                            if ui.button("Delete").clicked() { k.delete_id = Some(rec.id); ui.close(); }
                        });
                    }
                });
                if k.list.is_empty() { ui.label("No SSH keys yet. Import an existing key or generate Ed25519/RSA."); }
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.strong("Import or generate");
                egui::Grid::new("key-form").num_columns(2).show(ui, |ui| {
                    ui.label("Name"); ui.add(egui::TextEdit::singleline(&mut k.name).desired_width(260.)); ui.end_row();
                    ui.label("Private key path"); ui.add(egui::TextEdit::singleline(&mut k.private_path).hint_text("C:\\Users\\me\\.ssh\\id_ed25519").desired_width(260.)); ui.end_row();
                    ui.label("Folder"); ui.add(egui::TextEdit::singleline(&mut k.folder).desired_width(260.)); ui.end_row();
                    ui.label("Passphrase"); ui.add(egui::TextEdit::singleline(&mut k.passphrase).password(true).hint_text("for generate / encrypted key").desired_width(260.)); ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Import existing key").clicked() {
                        match sshkeys::import_path(&k.name, std::path::Path::new(k.private_path.trim()), &k.folder) {
                            Ok(rec) => {
                                if !k.passphrase.is_empty() {
                                    let _ = crate::vault::set_secret(&format!("ssh-key-pass:{}", rec.id), &k.passphrase);
                                    if let Ok(mut list) = sshkeys::load() {
                                        if let Some(x) = list.iter_mut().find(|x| x.id == rec.id) { x.encrypted = true; }
                                        let _ = sshkeys::save(&list);
                                    }
                                }
                                k.list = sshkeys::load().unwrap_or_default();
                                k.result = format!("Imported {} · {}\n{}", rec.name, rec.fingerprint, rec.public_key().unwrap_or_default());
                                crate::logging::activity(&self.extras.prefs.activity, "key", "import", &rec.name);
                            }
                            Err(e) => k.message = format!("Import failed: {e:#}"),
                        }
                    }
                    if ui.button("Generate Ed25519").clicked() {
                        let folder = xterm_core::platform::config_root().unwrap_or_default().join("ssh-keys");
                        match sshkeys::generate(&folder, if k.name.trim().is_empty() { "id" } else { k.name.trim() }, false, &k.passphrase, &k.folder) {
                            Ok(rec) => { k.list = sshkeys::load().unwrap_or_default(); k.private_path = rec.private_path.clone(); k.result = format!("Generated {} · {}\n{}", rec.name, rec.fingerprint, rec.public_key().unwrap_or_default()); k.message.clear(); }
                            Err(e) => k.message = format!("Generate failed: {e:#}"),
                        }
                    }
                    if ui.button("Generate RSA 3072").clicked() {
                        let folder = xterm_core::platform::config_root().unwrap_or_default().join("ssh-keys");
                        match sshkeys::generate(&folder, if k.name.trim().is_empty() { "id_rsa" } else { k.name.trim() }, true, &k.passphrase, &k.folder) {
                            Ok(rec) => { k.list = sshkeys::load().unwrap_or_default(); k.private_path = rec.private_path.clone(); k.result = format!("Generated {} · {}\n{}", rec.name, rec.fingerprint, rec.public_key().unwrap_or_default()); k.message.clear(); }
                            Err(e) => k.message = format!("Generate failed: {e:#}"),
                        }
                    }
                });
                ui.separator();
                ui.label("Selected key actions");
                if let Some(rec) = k.selected_record() {
                    ui.small(format!("{} · {} · encrypted={} · {}", rec.key_type, rec.fingerprint, rec.encrypted, sshkeys::associated_hosts(rec).join(", ")));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy public key").clicked() { if let Some(rec) = k.selected_record() { action = Some((0, rec.id)); } }
                    if ui.button("Export public").clicked() { if let Some(rec) = k.selected_record() { action = Some((1, rec.id)); } }
                    if ui.button("Export private…").clicked() && k.selected_record().is_some() { k.confirm_private_export = true; k.delete_id = None; }
                });
                if k.confirm_private_export {
                    ui.colored_label(Color32::LIGHT_RED, "Export private key in plain/encrypted original form? Store the destination securely.");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut k.export_private_path).hint_text("Destination path").desired_width(240.));
                        if ui.button("Confirm export").clicked() { if let Some(rec) = k.selected_record() { action = Some((2, rec.id)); } k.confirm_private_export = false; }
                        if ui.button("Cancel").clicked() { k.confirm_private_export = false; }
                    });
                }
                ui.separator();
                ui.strong("Deploy public key (ssh-copy-id equivalent)");
                let selected = k.host_choice.or_else(|| hosts.first().map(|h| h.id));
                egui::ComboBox::from_id_salt("key-deploy-host").selected_text(hosts.iter().find(|h| Some(h.id) == selected).map(|h| format!("{} ({}@{})", h.name, h.user, h.host)).unwrap_or_else(|| "Select saved host".into())).show_ui(ui, |ui| {
                    for h in &hosts { ui.selectable_value(&mut k.host_choice, Some(h.id), format!("{} ({}@{})", h.name, h.user, h.host)); }
                });
                if ui.add_enabled(k.selected_record().is_some() && selected.is_some(), egui::Button::new("Deploy and verify key")).clicked() {
                    if let (Some(rec), Some(hid)) = (k.selected_record(), selected) { k.deploy_key = Some(rec.id); action = Some((4, hid)); }
                }
                if k.delete_id.is_some() && !k.confirm_private_export {
                    ui.horizontal(|ui| {
                        ui.label("Delete key record?");
                        if ui.button("Delete").clicked() { if let Some(id) = k.delete_id.take() { action = Some((3, id)); } }
                        if ui.button("Cancel").clicked() { k.delete_id = None; }
                    });
                }
                if !k.result.is_empty() { ui.add(egui::Label::new(RichText::new(&k.result).monospace().size(11.)).selectable(true).wrap()); }
                if !k.message.is_empty() { ui.small(&k.message); }
            });
        });
        if let Some((code, id)) = action {
            let rec = k.list.iter().find(|r| r.id == id).cloned();
            match code {
                0 => {
                    if let Some(rec) = rec {
                        let pubk = rec.public_key()?;
                        ui.ctx().copy_text(pubk);
                        self.extras.keys.message = "Public key copied".into();
                    }
                }
                1 => {
                    if let Some(rec) = rec {
                        let dest = if self.extras.keys.export_public_path.is_empty() {
                            std::path::PathBuf::from(format!("{}-public.pub", rec.name))
                        } else {
                            std::path::PathBuf::from(&self.extras.keys.export_public_path)
                        };
                        sshkeys::export_public(&rec, &dest)?;
                        self.extras.keys.message = format!("Exported {}", dest.display());
                    }
                }
                2 => {
                    if let Some(rec) = rec {
                        let dest = std::path::PathBuf::from(&self.extras.keys.export_private_path);
                        ensure!(
                            !dest.as_os_str().is_empty(),
                            "Enter export destination path"
                        );
                        sshkeys::export_private(&rec, &dest)?;
                        self.extras.keys.message =
                            format!("Private key exported to {}", dest.display());
                    }
                }
                3 => {
                    sshkeys::remove(id, false)?;
                    self.extras.keys.list = sshkeys::load()?;
                    self.extras.keys.message = "Key record removed".into();
                }
                4 => {
                    if let Some(host) = hosts.iter().find(|h| h.id == id) {
                        let rec = self
                            .extras
                            .keys
                            .list
                            .iter()
                            .find(|r| r.id == self.extras.keys.deploy_key.unwrap_or(0))
                            .cloned();
                        if let Some(rec) = rec {
                            match sshkeys::deploy_public_key(host, &rec) {
                                Ok(msg) => self.extras.keys.result = msg,
                                Err(e) => {
                                    self.extras.keys.message = format!("Deploy failed: {e:#}")
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        self.record_activity("key", "manage", "SSH key manager");
        Ok(())
    }
    pub(super) fn tunnels_ui(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.tunnels.loaded {
            self.extras.tunnels.list = tunnels::load()?;
            self.extras.tunnels.loaded = true;
            if self.extras.tunnels.draft.id == 0 {
                self.extras.tunnels.draft = self
                    .extras
                    .tunnels
                    .list
                    .first()
                    .cloned()
                    .unwrap_or_default();
                if self.extras.tunnels.draft.id == 0 {
                    self.extras.tunnels.draft = TunnelRule::new(0, 1);
                }
            }
        }
        let hosts = crate::ssh::load().unwrap_or_default();
        let dashboard = crate::ipc::dashboard().ok();
        let activity = self.extras.prefs.activity.clone();
        let t = &mut self.extras.tunnels;
        t.error.clear();
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ New tunnel").clicked() {
                let host = hosts.first().map(|h| h.id).unwrap_or(0);
                t.draft = TunnelRule::new(host, t.list.len() + 1);
                t.editing = true;
            }
            if ui.button("Save").clicked() {
                if t.draft.id == 0 {
                    t.draft.id = tunnels::new_id(&t.list);
                }
                t.draft.name = t.draft.name.trim().to_owned();
                t.draft.group = t.draft.group.trim().to_owned();
                if let Some(host) = hosts.iter().find(|h| h.id == t.draft.host_id) {
                    match t.draft.validate(host) {
                        Ok(()) => {
                            if let Some(pos) = t.list.iter().position(|r| r.id == t.draft.id) {
                                t.list[pos] = t.draft.clone();
                            } else {
                                t.list.push(t.draft.clone());
                            }
                            if let Err(e) = tunnels::save(&t.list) {
                                t.error = e.to_string();
                            } else {
                                t.message = "Tunnel saved".into();
                            }
                        }
                        Err(e) => t.error = e.to_string(),
                    }
                } else {
                    t.error = "Select a saved SSH host".into();
                }
            }
        });
        ui.separator();
        // Reconcile running daemon tasks and auto-reconnect.
        let tasks = dashboard.as_ref().map(|d| &d.tasks);
        for (rule_id, rt) in t.running.iter_mut() {
            let task = tasks.and_then(|list| list.iter().find(|x| x.process.id == rt.task_id));
            match task {
                Some(task) if task.process.exit.is_none() => {
                    rt.attempts = 0;
                    rt.retry_at = None;
                    rt.last_error = None;
                }
                Some(task) if rt.wanted => {
                    rt.last_error =
                        Some(task.process.exit.clone().unwrap_or_else(|| "exited".into()));
                    let rule = t.list.iter().find(|r| r.id == *rule_id).cloned();
                    if rule.as_ref().is_some_and(|r| r.auto_reconnect) && rt.retry_at.is_none() {
                        rt.attempts += 1;
                        rt.retry_at = Some(
                            Instant::now() + Duration::from_secs((rt.attempts as u64 * 3).min(30)),
                        );
                    }
                }
                None if rt.wanted => {
                    let rule = t.list.iter().find(|r| r.id == *rule_id).cloned();
                    if rule.as_ref().is_some_and(|r| r.auto_reconnect) && rt.retry_at.is_none() {
                        rt.attempts += 1;
                        rt.retry_at = Some(
                            Instant::now() + Duration::from_secs((rt.attempts as u64 * 3).min(30)),
                        );
                    } else if rt.retry_at.is_none() {
                        rt.retry_at = Some(Instant::now());
                    }
                }
                _ => {}
            }
        }
        let due: Vec<u64> = t
            .running
            .iter()
            .filter_map(|(id, rt)| {
                (rt.wanted && rt.retry_at.is_some_and(|at| at <= Instant::now())).then_some(*id)
            })
            .collect();
        for id in due {
            if let Some(rule) = t.list.iter().find(|r| r.id == id).cloned() {
                match tunnels::start(&rule) {
                    Ok(task_id) => {
                        if let Some(rt) = t.running.get_mut(&id) {
                            rt.task_id = task_id;
                            rt.retry_at = None;
                            rt.started = Instant::now();
                            rt.last_error = None;
                        }
                    }
                    Err(e) => {
                        if let Some(rt) = t.running.get_mut(&id) {
                            rt.last_error = Some(format!("{e:#}"));
                            rt.retry_at = Some(Instant::now() + Duration::from_secs(10));
                        }
                    }
                }
            }
        }
        let list_snapshot = t.list.clone();
        let mut pending: Option<(u8, u64, String)> = None;
        let mut remove: Option<u64> = None;
        egui::ScrollArea::vertical().id_salt("tunnel-list").max_height(160.).show(ui, |ui| {
            if list_snapshot.is_empty() { ui.label("No forwarding rules. Create a local (-L), remote (-R) or SOCKS5 (-D) tunnel bound to a saved SSH host."); }
            for rule in &list_snapshot {
                let host = hosts.iter().find(|h| h.id == rule.host_id).map(|h| h.name.clone()).unwrap_or_else(|| "missing host".into());
                let rt = t.running.get(&rule.id);
                ui.push_id(rule.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.selectable_label(t.draft.id == rule.id, format!("{}{} {}", if rule.favorite { "★ " } else { "" }, rule.name, rule.summary())).on_hover_text(format!("Host: {host} · group: {}", if rule.group.is_empty() { "-" } else { &rule.group })).clicked() {
                            t.draft = rule.clone(); t.editing = true;
                        }
                        let active = rt.is_some_and(|r| r.wanted && r.last_error.is_none());
                        if active {
                            ui.colored_label(Color32::LIGHT_GREEN, if let Some(rt) = rt { format!("● {}s{}", rt.started.elapsed().as_secs(), if rt.retry_at.is_some() { " reconnecting" } else { "" }) } else { "●".into() });
                            if ui.small_button("Stop").clicked() { pending = Some((1, rule.id, String::new())); }
                        } else if rt.is_some_and(|r| r.retry_at.is_some()) {
                            ui.colored_label(Color32::YELLOW, "↻ reconnecting");
                            if ui.small_button("Cancel").clicked() { pending = Some((1, rule.id, String::new())); }
                        } else if ui.small_button("Start").clicked() { pending = Some((0, rule.id, String::new())); }
                        if ui.small_button("Duplicate").clicked() { pending = Some((2, rule.id, String::new())); }
                        if ui.small_button("Delete…").clicked() { remove = Some(rule.id); }
                    });
                    if let Some(err) = rt.and_then(|r| r.last_error.as_ref()) { ui.colored_label(Color32::LIGHT_RED, err); }
                });
            }
        });
        if let Some(id) = remove {
            t.list.retain(|r| r.id != id);
            t.running.remove(&id);
            tunnels::save(&t.list)?;
            if t.draft.id == id {
                t.editing = false;
            }
        }
        if let Some((op, id, _)) = pending {
            let rule = t.list.iter().find(|r| r.id == id).cloned();
            match op {
                0 => {
                    if let Some(rule) = rule {
                        if !rule.auto_reconnect && rule.listen == 0 {
                            t.error = "Invalid tunnel".into();
                        } else {
                            let existing = t.running.get(&id).and_then(|r| {
                                dashboard.as_ref().and_then(|d| {
                                    d.tasks.iter().find(|x| x.process.id == r.task_id)
                                })
                            });
                            if existing.is_some_and(|x| x.process.exit.is_none()) {
                                t.running
                                    .entry(id)
                                    .or_insert(RunningTunnel {
                                        task_id: 0,
                                        started: Instant::now(),
                                        retry_at: None,
                                        attempts: 0,
                                        last_error: None,
                                        wanted: false,
                                    })
                                    .wanted = true;
                            } else {
                                match tunnels::start(&rule) {
                                    Ok(task_id) => {
                                        t.running.insert(
                                            id,
                                            RunningTunnel {
                                                task_id,
                                                started: Instant::now(),
                                                retry_at: None,
                                                attempts: 0,
                                                last_error: None,
                                                wanted: true,
                                            },
                                        );
                                        crate::logging::activity(
                                            &activity, "tunnel", "start", &rule.name,
                                        );
                                    }
                                    Err(e) => {
                                        t.error = format!("{e:#}");
                                        crate::logging::system(
                                            "ERROR",
                                            "tunnel",
                                            "tunnel.start_failed",
                                            &format!("{}: {e:#}", rule.name),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                1 => {
                    if let Some(rt) = t.running.get_mut(&id) {
                        rt.wanted = false;
                        rt.retry_at = None;
                        let task_id = rt.task_id;
                        let _ = tunnels::stop(task_id);
                    }
                    if let Some(rule) = rule {
                        crate::logging::activity(&activity, "tunnel", "stop", &rule.name);
                    }
                }
                2 => {
                    if let Some(mut copy) = rule {
                        copy.id = 0;
                        copy.name.push_str(" copy");
                        copy.id = tunnels::new_id(&t.list);
                        t.list.push(copy);
                        tunnels::save(&t.list)?;
                    }
                }
                _ => {}
            }
        }
        ui.separator();
        // Group controls.
        let groups: Vec<String> = t
            .list
            .iter()
            .map(|r| r.group.clone())
            .filter(|g| !g.is_empty())
            .collect();
        if !groups.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Groups:");
                let mut names = groups.clone();
                names.sort();
                names.dedup();
                for g in names {
                    if ui.small_button(format!("Start {g}")).clicked() {
                        for rule in t.list.iter().filter(|r| r.group == g) {
                            if let Ok(task_id) = tunnels::start(rule) {
                                t.running.insert(
                                    rule.id,
                                    RunningTunnel {
                                        task_id,
                                        started: Instant::now(),
                                        retry_at: None,
                                        attempts: 0,
                                        last_error: None,
                                        wanted: true,
                                    },
                                );
                            }
                        }
                    }
                    if ui.small_button(format!("Stop {g}")).clicked() {
                        for rule in t.list.iter().filter(|r| r.group == g) {
                            if let Some(rt) = t.running.get_mut(&rule.id) {
                                rt.wanted = false;
                                let tid = rt.task_id;
                                let _ = tunnels::stop(tid);
                            }
                        }
                    }
                }
            });
        }
        // Editor
        if t.editing {
            ui.separator();
            ui.strong("Tunnel editor");
            let rule = &mut t.draft;
            egui::Grid::new("tunnel-edit")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut rule.name).desired_width(260.));
                    ui.end_row();
                    ui.label("Host");
                    egui::ComboBox::from_id_salt("tunnel-host")
                        .selected_text(
                            hosts
                                .iter()
                                .find(|h| h.id == rule.host_id)
                                .map(|h| h.name.clone())
                                .unwrap_or_else(|| "Select host".into()),
                        )
                        .show_ui(ui, |ui| {
                            for h in &hosts {
                                ui.selectable_value(&mut rule.host_id, h.id, &h.name);
                            }
                        });
                    ui.end_row();
                    ui.label("Type");
                    egui::ComboBox::from_id_salt("tunnel-kind")
                        .selected_text(format!("{:?}", rule.kind))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut rule.kind, TunnelKind::Local, "Local (-L)");
                            ui.selectable_value(&mut rule.kind, TunnelKind::Remote, "Remote (-R)");
                            ui.selectable_value(&mut rule.kind, TunnelKind::Socks, "SOCKS5 (-D)");
                        });
                    ui.end_row();
                    ui.label("Bind address");
                    ui.add(egui::TextEdit::singleline(&mut rule.bind).desired_width(160.));
                    ui.end_row();
                    ui.label("Listen port");
                    ui.add(egui::DragValue::new(&mut rule.listen).range(1..=65535));
                    ui.end_row();
                    if rule.kind != TunnelKind::Socks {
                        ui.label("Destination host");
                        ui.add(egui::TextEdit::singleline(&mut rule.dest_host).desired_width(220.));
                        ui.end_row();
                        ui.label("Destination port");
                        ui.add(egui::DragValue::new(&mut rule.dest_port).range(1..=65535));
                        ui.end_row();
                    }
                    ui.label("Group");
                    ui.add(egui::TextEdit::singleline(&mut rule.group).desired_width(180.));
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                ui.checkbox(&mut rule.favorite, "Favorite");
                ui.checkbox(&mut rule.auto_reconnect, "Auto reconnect");
            });
        }
        if !t.message.is_empty() {
            ui.small(&t.message);
        }
        if !t.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &t.error);
        }
        Ok(())
    }
    pub(super) fn logs_ui(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<()> {
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["System Logs", "User Activity", "Diagnostic Report"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.extras.logs.tab, i as u8, *name);
            }
        });
        ui.separator();
        let tab = self.extras.logs.tab;
        match tab {
            0 => {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.extras.logs.search)
                            .hint_text("Search logs")
                            .desired_width(180.),
                    );
                    egui::ComboBox::from_id_salt("log-sev")
                        .selected_text(if self.extras.logs.severity.is_empty() {
                            "All severities".into()
                        } else {
                            self.extras.logs.severity.clone()
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.extras.logs.severity,
                                String::new(),
                                "All severities",
                            );
                            for s in ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"] {
                                ui.selectable_value(&mut self.extras.logs.severity, s.into(), s);
                            }
                        });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.extras.logs.component)
                            .hint_text("Component")
                            .desired_width(100.),
                    );
                    if ui.button("Refresh").clicked() {
                        self.extras.logs.message = "Refreshed".into();
                    }
                    if ui.button("Copy entry").clicked() {
                        if let Some(row) = self
                            .extras
                            .logs
                            .selected
                            .and_then(|i| crate::logging::read_system(500).get(i).cloned())
                        {
                            ui.ctx().copy_text(format!(
                                "{} [{}] {} {}: {}",
                                row.time, row.severity, row.component, row.event, row.detail
                            ));
                        }
                    }
                    if ui.button("Open folder").clicked() {
                        open_log_folder();
                    }
                    if ui.button("Clear system logs…").clicked() {
                        self.extras.logs.clear_confirm = true;
                    }
                });
                if self.extras.logs.clear_confirm {
                    ui.colored_label(Color32::LIGHT_RED, "Clear local system logs? Diagnostic logs will be recreated on next events.");
                    ui.horizontal(|ui| {
                        if ui.button("Clear").clicked() {
                            let _ = crate::logging::clear_logs();
                            self.extras.logs.clear_confirm = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.extras.logs.clear_confirm = false;
                        }
                    });
                }
                let q = self.extras.logs.search.to_lowercase();
                let sev = self.extras.logs.severity.clone();
                let comp = self.extras.logs.component.to_lowercase();
                let rows: Vec<_> = crate::logging::read_system(500)
                    .into_iter()
                    .filter(|r| {
                        (sev.is_empty() || r.severity == sev)
                            && (comp.is_empty() || r.component.to_lowercase().contains(&comp))
                            && (q.is_empty()
                                || format!(
                                    "{} {} {} {} {}",
                                    r.severity, r.component, r.event, r.detail, r.source
                                )
                                .to_lowercase()
                                .contains(&q))
                    })
                    .collect();
                ui.ctx().request_repaint_after(Duration::from_secs(2));
                egui::ScrollArea::vertical()
                    .id_salt("system-log")
                    .max_height(350.)
                    .show(ui, |ui| {
                        if rows.is_empty() {
                            ui.label("No matching log entries.");
                        }
                        for (i, r) in rows.iter().enumerate() {
                            let color = match r.severity.as_str() {
                                "ERROR" => Color32::LIGHT_RED,
                                "WARN" => Color32::from_rgb(230, 190, 100),
                                _ => colors::FOREGROUND,
                            };
                            let text = format!(
                                "{} [{:<5}] {:<12} {}: {}",
                                r.time, r.severity, r.component, r.event, r.detail
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(text).monospace().size(11.).color(color),
                                    )
                                    .selected(self.extras.logs.selected == Some(i))
                                    .wrap(),
                                )
                                .on_hover_text(&r.source)
                                .clicked()
                            {
                                self.extras.logs.selected = Some(i);
                            }
                        }
                    });
            }
            1 => {
                let mut settings = self.extras.prefs.activity.clone();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(
                            &mut settings.enabled,
                            "Enable local activity history (optional, off by default)",
                        )
                        .changed()
                    {
                        let mut p = self.extras.prefs.clone();
                        p.activity = settings.clone();
                        let _ = self.save_prefs(p);
                    }
                    ui.add(
                        egui::DragValue::new(&mut settings.retention_days)
                            .range(1..=365)
                            .suffix(" days"),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, field) in [
                        ("launches", &mut settings.launches),
                        ("navigation", &mut settings.navigation),
                        ("SSH", &mut settings.ssh),
                        ("snippets", &mut settings.snippets),
                        ("hosts", &mut settings.hosts),
                        ("keys", &mut settings.keys),
                        ("tunnels", &mut settings.tunnels),
                        ("config", &mut settings.configuration),
                        ("workspaces", &mut settings.workspaces),
                    ] {
                        ui.checkbox(field, name);
                    }
                });
                if settings != self.extras.prefs.activity {
                    let mut p = self.extras.prefs.clone();
                    p.activity = settings;
                    let _ = self.save_prefs(p);
                }
                let rows = crate::logging::activity_rows();
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!(
                        "{} records · stored only at {}",
                        rows.len(),
                        crate::logging::activity_file()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    ));
                    if ui.button("Clear all activity…").clicked() {
                        self.extras.logs.clear_confirm = true;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.extras.logs.export_path)
                            .hint_text("Export path")
                            .desired_width(200.),
                    );
                    if ui.button("Export").clicked()
                        && !self.extras.logs.export_path.trim().is_empty()
                    {
                        match crate::logging::export_activity(std::path::Path::new(
                            self.extras.logs.export_path.trim(),
                        )) {
                            Ok(n) => {
                                self.extras.logs.message = format!("Exported {n} activity records")
                            }
                            Err(e) => self.extras.logs.message = format!("Export failed: {e:#}"),
                        }
                    }
                });
                if self.extras.logs.clear_confirm {
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            "Delete all optional activity history?",
                        );
                        if ui.button("Delete all").clicked() {
                            let _ = crate::logging::clear_activity();
                            self.extras.logs.clear_confirm = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.extras.logs.clear_confirm = false;
                        }
                    });
                }
                egui::ScrollArea::vertical().id_salt("activity-log").max_height(310.).show(ui, |ui| {
                    if rows.is_empty() { ui.label("No activity recorded. Enable activity history above to keep optional local records; system logs stay independent and always on."); }
                    for (i, v) in rows.iter().rev().enumerate() {
                        let text = format!("{} {} {} — {}", v.get("time").and_then(|x| x.as_u64()).unwrap_or(0), v.get("category").and_then(|x| x.as_str()).unwrap_or(""), v.get("action").and_then(|x| x.as_str()).unwrap_or(""), v.get("detail").and_then(|x| x.as_str()).unwrap_or(""));
                        ui.horizontal(|ui| {
                            ui.monospace(&text);
                            if ui.small_button("Delete").clicked() { delete_activity_line(rows.len()-1-i); }
                        });
                    }
                });
            }
            _ => {
                ui.label("Generate a sanitized local diagnostic report for troubleshooting. Includes version, OS/CPU, settings summary, daemon status and redacted recent logs; never includes passwords, vault contents, tokens or terminal output.");
                if ui.button("Generate diagnostic report").clicked() {
                    match crate::logging::diagnostic_report() {
                        Ok((path, report)) => {
                            self.extras.logs.report = report;
                            self.extras.logs.message = format!("Saved {}", path.display());
                        }
                        Err(e) => self.extras.logs.message = format!("Report failed: {e:#}"),
                    }
                }
                if !self.extras.logs.message.is_empty() {
                    ui.small(&self.extras.logs.message);
                }
                if !self.extras.logs.report.is_empty() {
                    ui.horizontal(|ui| {
                        if ui.button("Copy report").clicked() {
                            ui.ctx().copy_text(self.extras.logs.report.clone());
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("report")
                        .max_height(300.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&self.extras.logs.report)
                                        .monospace()
                                        .size(11.),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        });
                }
            }
        }
        let _ = d;
        Ok(())
    }
}
impl KeysUi {
    fn editing_id(&self) -> Option<u64> {
        self.list
            .iter()
            .find(|k| k.private_path == self.private_path && !self.private_path.is_empty())
            .map(|k| k.id)
    }
    fn selected_record(&self) -> Option<&KeyRecord> {
        self.editing_id()
            .and_then(|id| self.list.iter().find(|k| k.id == id))
    }
}
fn open_log_folder() {
    if let Ok(dir) = xterm_core::platform::log_root() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = if cfg!(windows) {
            std::process::Command::new("explorer.exe").arg(&dir).spawn()
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(&dir).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(&dir).spawn()
        };
    }
}
fn delete_activity_line(index: usize) {
    if let Ok(path) = crate::logging::activity_file() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let mut lines: Vec<&str> = text.lines().collect();
            if index < lines.len() {
                lines.remove(index);
            }
            let mut out = lines.join("\n");
            out.push('\n');
            let _ = std::fs::write(path, out);
        }
    }
}

fn perform_snippet(
    ctx: &egui::Context,
    tabs: &mut [Tab],
    current: usize,
    command: &str,
    action: SnippetAction,
) {
    if tabs.is_empty() {
        return;
    }
    let tab = &mut tabs[current.min(tabs.len() - 1)];
    match action {
        SnippetAction::Copy => ctx.copy_text(command.to_string()),
        SnippetAction::Insert => tab.pane().snippet_input(command, false),
        SnippetAction::Run => tab.pane().snippet_input(command, true),
    }
}
