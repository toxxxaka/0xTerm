//! v1.0.3 workspace managers integrated into the native UI.
use super::*;
use crate::snippets::{self, Snippet};
use crate::sshkeys::{self, KeyRecord};
use crate::tunnels::{self, TunnelKind, TunnelRule};
use anyhow::ensure;
use egui::{Align2, Frame, Stroke};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct SnippetsUi {
    pub loaded: bool,
    list: Vec<Snippet>,
    filter: Option<(String, String, String, bool, bool)>,
    order: Vec<usize>,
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
    target: Option<(usize, usize)>,
    selected: Option<u64>,
}
impl SnippetsUi {
    fn selected_id(&self) -> Option<u64> {
        self.selected
    }
    pub(super) fn has_modal(&self) -> bool {
        self.pending.is_some() || self.confirm_delete.is_some()
    }
}
struct SnippetPending {
    snippet: Snippet,
    pane: usize,
    action: SnippetAction,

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

#[derive(Default, Copy, Clone, PartialEq)]
enum KeyView {
    #[default]
    Inspect,
    Generate,
    Import,
    Deploy,
    Export,
}
#[derive(Default)]
pub(super) struct KeysUi {
    view: KeyView,
    rsa: bool,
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
    public_export: bool,
    clipboard: String,
    rsa4096: bool,
    selected: Option<u64>,
    export_private_path: String,
    confirm_private_export: bool,
    search: String,
    worker: Option<std::sync::mpsc::Receiver<Result<String>>>,
}
pub(super) struct TunnelsUi {
    loaded: bool,
    list: Vec<TunnelRule>,
    search: String,
    checked: Option<Instant>,
    draft: TunnelRule,
    editing: bool,
    message: String,
    error: String,
    running: BTreeMap<u64, RunningTunnel>,
    deleting: Option<u64>,
    guided: bool,
    port_check: Option<(String, bool)>,
    confirm_expose: Option<u64>,
}
impl Default for TunnelsUi {
    fn default() -> Self {
        Self {
            loaded: false,
            list: Vec::new(),
            search: String::new(),
            checked: None,
            draft: TunnelRule::default(),
            editing: false,
            message: String::new(),
            error: String::new(),
            running: BTreeMap::new(),
            deleting: None,
            guided: true,
            port_check: None,
            confirm_expose: None,
        }
    }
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
    selected: Option<String>,
    records: Vec<crate::logging::LogEntry>,
    refreshed: Option<Instant>,
    hours: u32,
    message: String,
    report: String,
    export_path: String,
    clear_confirm: bool,
    paused: bool,
}

impl TerminalApp {
    pub(super) fn snippets_ui(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.snippets.loaded {
            match snippets::load() {
                Ok(list) => {
                    self.extras.snippets.list = list;
                    self.extras.snippets.filter = None;
                    self.extras.snippets.loaded = true;
                }
                Err(e) => {
                    self.extras.snippets.loaded = true;
                    self.extras.snippets.message = format!("Could not load snippets.json: {e:#}");
                }
            }
        }
        let s = &mut self.extras.snippets;
        let mut execute: Option<(Snippet, SnippetAction, bool)> = None;
        let mut save_list = false;
        let ink = design::Ink::of(ui);
        let rc = design::route(Custom).color_ui(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            let (tile, _) = ui.allocate_exact_size(egui::vec2(30., 30.), Sense::hover());
            ui.painter()
                .rect_filled(tile, 8, ink.surface.lerp_to_gamma(rc, 0.18));
            chrome::glyph(ui, Custom, tile.center(), rc);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                design::kicker_text(ui, "T-01 / SNIPPETS", rc);
                ui.label(
                    RichText::new("Snippets")
                        .font(design::display(18.))
                        .color(ink.text),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("×").frame(false))
                    .on_hover_text("Close panel")
                    .clicked()
                {
                    s.editing = None;
                    self.extras.snippets_open = false;
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("+ New").strong().color(ink.on_primary))
                            .fill(ink.primary)
                            .stroke(Stroke::new(1., ink.primary_border))
                            .min_size(egui::vec2(0., 30.)),
                    )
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
            });
        });
        if !self.extras.snippets_open {
            return Ok(());
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add(
                egui::TextEdit::singleline(&mut s.search)
                    .hint_text("Search snippets, tags, commands…")
                    .desired_width((ui.available_width() - 124.).max(100.))
                    .background_color(ink.field)
                    .margin(egui::Margin::symmetric(8, 6)),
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
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
                ui.selectable_value(&mut s.folder, String::new(), "All folders");
                for f in folders {
                    ui.selectable_value(&mut s.folder, f.clone(), f);
                }
            });
        }
        ui.separator();
        let mut back = false;
        let mut editing = s.editing.take();
        if let Some(e) = editing.as_mut() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let mut go_back = false;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("← Back").size(design::SMALL).color(ink.muted),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    go_back = true;
                }
                if go_back {
                    back = true;
                }
                ui.label(
                    RichText::new(if e.name.trim().is_empty() {
                        "Snippet editor".to_owned()
                    } else {
                        e.name.clone()
                    })
                    .font(design::display(18.))
                    .color(ink.text),
                );
            });
            if !back {
                egui::Grid::new("snippet-edit-grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Name").color(ink.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut e.name)
                                .desired_width(ui.available_width().max(120.))
                                .background_color(ink.field),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Description").color(ink.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut e.description)
                                .desired_width(ui.available_width().max(120.))
                                .background_color(ink.field),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Folder").color(ink.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut e.folder)
                                .hint_text("Prod/Linux")
                                .desired_width(ui.available_width().max(120.))
                                .background_color(ink.field),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Tags").color(ink.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut s.edit_tags)
                                .hint_text("ops, disk, sudo")
                                .desired_width(ui.available_width().max(120.))
                                .background_color(ink.field),
                        );
                        ui.end_row();
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut e.favorite, "Favorite");
                    ui.checkbox(&mut e.pinned, "Pinned");
                });
                design::kicker_text(ui, "COMMAND · LITERAL BY DEFAULT", ink.subtle);
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                    shell_layouter(ui, buf.as_str(), wrap)
                };
                egui::ScrollArea::vertical()
                    .id_salt("snippet-editor-scroll")
                    .max_height((ui.available_height() - 92.).max(120.))
                    .show(ui, |ui| {

                        ui.add(
                            egui::TextEdit::multiline(&mut e.command)
                                .code_editor()
                                .desired_rows(8)
                                .desired_width(f32::INFINITY)
                                .background_color(ink.field)
                                .layouter(&mut layouter),
                        );
                        ui.checkbox(&mut e.parameterized,"Parameterized");
                        if e.parameterized{
                            ui.small("Use @{name}, escape as @@{name}. Values are inserted verbatim. Check shell quoting.");
                            let mut remove=None;
                            for (i,p) in e.parameters.iter_mut().enumerate(){
                                ui.push_id(i,|ui|{
                                    ui.horizontal_wrapped(|ui|{
                                        ui.add(egui::TextEdit::singleline(&mut p.name).hint_text("Name").desired_width(95.));
                                        ui.add(egui::TextEdit::singleline(&mut p.default).hint_text("Default").desired_width(95.));
                                        ui.checkbox(&mut p.optional,"Optional");
                                        if ui.button("Remove").clicked(){remove=Some(i);}
                                    });
                                    ui.add(egui::TextEdit::singleline(&mut p.description).hint_text("Description"));
                                });
                            }
                            if let Some(i)=remove{e.parameters.remove(i);}
                            if ui.button("+ Parameter").clicked(){e.parameters.push(Default::default());}
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                    let save_clicked = ui
                        .add(
                            egui::Button::new(RichText::new("Save").strong().color(ink.on_primary))
                                .fill(ink.primary)
                                .stroke(Stroke::new(1., ink.primary_border))
                                .min_size(egui::vec2(0., 32.)),
                        )
                        .clicked();
                    if save_clicked {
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
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copy").size(design::META).color(ink.muted),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        execute = Some((e.clone(), SnippetAction::Copy, false));
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Insert").size(design::META).color(ink.muted),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        execute = Some((e.clone(), SnippetAction::Insert, false));
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Run").size(design::META).color(ink.link),
                            )
                            .fill(ink.selected),
                        )
                        .clicked()
                    {
                        execute = Some((e.clone(), SnippetAction::Run, false));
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
                                s.filter = None;
                                s.message = format!("Imported {n} snippets");
                            }
                            Err(e) => s.message = format!("Import failed: {e}"),
                        }
                    }
                });
            }
        } else {
            let filter = (
                s.search.clone(),
                s.folder.clone(),
                s.tag.clone(),
                s.favorites,
                s.recent,
            );
            if s.filter.as_ref() != Some(&filter) {
                s.order = snippets::sorted_view(
                    &s.list,
                    &s.search,
                    &s.folder,
                    &s.tag,
                    s.favorites,
                    s.recent,
                );
                s.filter = Some(filter);
            }
            let idx = &s.order;
            if s.list.is_empty() {
                ui.add_space(8.);
                design::empty(
                    ui,
                    "No snippets yet",
                    "Create reusable commands with folders, tags and variables.",
                );
                ui.add_space(6.);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ Create snippet")
                                .strong()
                                .color(ink.on_primary),
                        )
                        .fill(ink.primary)
                        .stroke(Stroke::new(1., ink.primary_border)),
                    )
                    .clicked()
                {
                    s.editing = Some(Snippet {
                        id: snippets::new_id(&s.list),
                        ..Default::default()
                    });
                    s.edit_tags.clear();
                    s.message.clear();
                }
            } else {
                ui.small(format!("{} of {} snippets", idx.len(), s.list.len()));
                egui::ScrollArea::vertical()
                    .id_salt(("snippet-panel-list", &s.filter))
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - 58.).max(120.))
                    .show_rows(ui, 92., idx.len(), |ui, range| {
                        for &i in &idx[range] {
                            let item = s.list[i].clone();
                            ui.push_id(item.id, |ui| {
                                design::card(ui).inner_margin(8).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(74.);
                                    let label = format!(
                                        "{}{}{}",
                                        if item.pinned { "◆ " } else { "" },
                                        if item.favorite { "★ " } else { "" },
                                        item.name
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(label)
                                                    .font(design::display(14.))
                                                    .color(ink.text),
                                            )
                                            .frame(false),
                                        )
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
                                    let preview = if item.description.is_empty() {
                                        item.command.lines().next().unwrap_or("")
                                    } else {
                                        &item.description
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(preview)
                                                .font(design::mono(10.5))
                                                .color(design::Ink::of(ui).muted),
                                        )
                                        .truncate(),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(6., 4.);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Copy")
                                                        .size(design::SMALL)
                                                        .color(ink.muted),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            execute =
                                                Some((item.clone(), SnippetAction::Copy, false));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Insert")
                                                        .size(design::SMALL)
                                                        .color(ink.muted),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            execute =
                                                Some((item.clone(), SnippetAction::Insert, false));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Run")
                                                        .size(design::SMALL)
                                                        .color(ink.link),
                                                )
                                                .fill(ink.selected),
                                            )
                                            .clicked()
                                        {
                                            execute =
                                                Some((item.clone(), SnippetAction::Run, false));
                                        }
                                    });
                                    ui.response().context_menu(|ui| {
                                        if ui.button("Edit").clicked() {
                                            s.editing = Some(item.clone());
                                            s.edit_tags = item.tags.join(", ");
                                            ui.close();
                                        }
                                        if ui.button("Copy").clicked() {
                                            execute =
                                                Some((item.clone(), SnippetAction::Copy, false));
                                            ui.close();
                                        }
                                        if ui.button("Insert").clicked() {
                                            execute =
                                                Some((item.clone(), SnippetAction::Insert, false));
                                            ui.close();
                                        }
                                        if ui.button("Run").clicked() {
                                            execute =
                                                Some((item.clone(), SnippetAction::Run, false));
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
                        }
                    });
            }
            if let Some(id) = s.confirm_delete {
                if let Some(yes) = confirm(
                    ui.ctx(),
                    ("snippet", id),
                    "Delete snippet?",
                    "The saved command will be removed.",
                    "Delete",
                ) {
                    s.confirm_delete = None;
                    if yes {
                        s.list.retain(|x| x.id != id);
                        save_list = true;
                    }
                }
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
                            s.filter = None;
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
        if save_list {
            s.filter = None;
            snippets::save(&s.list)?;
        }
        if let Some((snippet, action, _)) = execute {
            if let Err(e) = self.begin_snippet(ui.ctx(), snippet, action) {
                self.extras.snippets.message = e.to_string();
            }
        }
        if let Err(e) = self.snippet_pending_dialog(ui.ctx()) {
            self.extras.snippets.message = e.to_string();
        }
        Ok(())
    }
    pub(super) fn snippets_page(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.snippets.loaded {
            match snippets::load() {
                Ok(list) => {
                    self.extras.snippets.list = list;
                    self.extras.snippets.filter = None;
                    self.extras.snippets.loaded = true;
                }
                Err(e) => {
                    self.extras.snippets.loaded = true;
                    self.extras.snippets.message = format!("Could not load snippets.json: {e:#}");
                }
            }
        }
        let en = self.extras.prefs.appearance.english;
        let ink = design::Ink::of(ui);
        let pane_choices: Vec<(usize, usize, String)> = self
            .tabs
            .iter()
            .enumerate()
            .flat_map(|(ti, t)| {
                t.panes
                    .iter()
                    .enumerate()
                    .map(move |(pi, p)| (ti, pi, format!("{} / {}  #{}", t.name, p.name, p.id)))
            })
            .collect();
        let mut save_list = false;
        let mut execute: Option<(Snippet, SnippetAction)> = None;
        let mut duplicate: Option<Snippet> = None;
        let mut delete_id: Option<u64> = None;
        {
            let s = &mut self.extras.snippets;
            if s.target.is_none() {
                s.target = Some((self.current, self.tabs[self.current].active));
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut s.search)
                        .hint_text(if en {
                            "Search snippets, tags, commands…"
                        } else {
                            "Поиск по сниппетам, меткам, командам…"
                        })
                        .desired_width(300.)
                        .background_color(ink.field)
                        .margin(egui::Margin::symmetric(10, 7)),
                );
                ui.toggle_value(
                    &mut s.favorites,
                    if en {
                        "★ Favorites"
                    } else {
                        "★ Избранное"
                    },
                );
                ui.toggle_value(&mut s.recent, if en { "Recent" } else { "Недавние" });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(design::primary_button(
                            ui,
                            if en {
                                "+ New snippet"
                            } else {
                                "+ Новый сниппет"
                            },
                        ))
                        .clicked()
                    {
                        s.editing = Some(Snippet {
                            id: snippets::new_id(&s.list),
                            ..Default::default()
                        });
                        s.edit_tags.clear();
                        s.message.clear();
                    }
                    if ui
                        .button(if en {
                            "Quick panel  Ctrl+Shift+K"
                        } else {
                            "Быстрая панель  Ctrl+Shift+K"
                        })
                        .clicked()
                    {
                        self.extras.snippets_open = true;
                    }
                });
            });
            ui.add_space(6.);
            let filter = (
                s.search.clone(),
                s.folder.clone(),
                s.tag.clone(),
                s.favorites,
                s.recent,
            );
            if s.filter.as_ref() != Some(&filter) {
                s.order = snippets::sorted_view(
                    &s.list,
                    &s.search,
                    &s.folder,
                    &s.tag,
                    s.favorites,
                    s.recent,
                );
                s.filter = Some(filter);
            }
            let mut folders: Vec<String> = s
                .list
                .iter()
                .map(|x| x.folder.clone())
                .filter(|f| !f.is_empty())
                .collect();
            folders.sort();
            folders.dedup();
            let mut tags: Vec<String> =
                s.list.iter().flat_map(|x| x.tags.iter().cloned()).collect();
            tags.sort();
            tags.dedup();
            reference::pair(ui, 0.34, |ui, right| {
                if !right {
                    reference::panel(ui, false).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        reference::section(ui, if en { "Library" } else { "Библиотека" });
                        reference::caption(ui, &format!("{} / {}", s.order.len(), s.list.len()));
                        ui.add_space(4.);
                        if !folders.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
                                if ui.selectable_label(s.folder.is_empty(), if en { "All folders" } else { "Все папки" }).clicked() {
                                    s.folder.clear();
                                }
                                for f in &folders {
                                    if ui.selectable_label(s.folder == *f, f).clicked() {
                                        s.folder = f.clone();
                                    }
                                }
                            });
                        }
                        if !tags.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
                                if ui.selectable_label(s.tag.is_empty(), if en { "All tags" } else { "Все метки" }).clicked() {
                                    s.tag.clear();
                                }
                                for t in &tags {
                                    if ui.selectable_label(s.tag == *t, format!("#{t}")).clicked() {
                                        s.tag = if s.tag == *t { String::new() } else { t.clone() };
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if s.order.is_empty() {
                            design::empty(
                                ui,
                                if s.list.is_empty() {
                                    if en { "No snippets yet" } else { "Сниппетов пока нет" }
                                } else {
                                    if en { "No matching snippets" } else { "Ничего не найдено" }
                                },
                                if en { "Create reusable commands with folders, tags and optional parameters." } else { "Создавайте команды с папками, метками и параметрами." },
                            );
                        }
                        let idx = s.order.clone();
                        egui::ScrollArea::vertical()
                            .id_salt("snippets-page-list")
                            .max_height(ui.available_height().clamp(200., 620.))
                            .show_rows(ui, 62., idx.len(), |ui, range| {
                                for &i in &idx[range] {
                                    let item = s.list[i].clone();
                                    let selected = s.editing.as_ref().is_some_and(|e| e.id == item.id);
                                    let name = format!("{}{}{}", if item.pinned { "◆ " } else { "" }, if item.favorite { "★ " } else { "" }, item.name);
                                    let detail = if item.folder.is_empty() { item.description.clone() } else { format!("{} · {}", item.folder, item.description) };
                                    let r = reference::row(ui, selected, &name, &detail);
                                    if r.clicked() {
                                        s.editing = Some(item.clone());
                                        s.edit_tags = item.tags.join(", ");
                                        s.message.clear();
                                    }
                                    r.context_menu(|ui| {
                                        if ui.button(if en { "Edit" } else { "Изменить" }).clicked() {
                                            s.editing = Some(item.clone());
                                            s.edit_tags = item.tags.join(", ");
                                            ui.close();
                                        }
                                        if ui.button(if en { "Duplicate" } else { "Дублировать" }).clicked() {
                                            duplicate = Some(item.clone());
                                            ui.close();
                                        }
                                        if ui.button(if en { "Delete" } else { "Удалить" }).clicked() {
                                            delete_id = Some(item.id);
                                            ui.close();
                                        }
                                    });
                                }
                            });
                    });
                } else {
                    reference::panel(ui, true).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(e) = s.editing.as_mut() {
                            let mut back = false;
                            ui.horizontal(|ui| {
                                if ui.small_button(if en { "← Back to details" } else { "← Назад" }).clicked() {
                                    back = true;
                                }
                                ui.label(RichText::new(if e.name.trim().is_empty() { if en { "New snippet" } else { "Новый сниппет" } } else { &e.name }).font(design::display(18.)).color(ink.text));
                            });
                            if back {
                                s.editing = None;
                            } else {
                                ui.add_space(6.);
                                egui::Grid::new("snippets-page-form").num_columns(2).spacing([10., 6.]).show(ui, |ui| {
                                    for (label, field, hint) in [
                                        (if en { "Name" } else { "Имя" }, &mut e.name, if en { "Restart nginx" } else { "Перезапуск nginx" }),
                                        (if en { "Description" } else { "Описание" }, &mut e.description, ""),
                                        (if en { "Folder" } else { "Папка" }, &mut e.folder, "Prod/Linux"),
                                    ] {
                                        ui.label(RichText::new(label).color(ink.muted));
                                        ui.add(egui::TextEdit::singleline(field).hint_text(hint).desired_width(ui.available_width().min(480.)).background_color(ink.field));
                                        ui.end_row();
                                    }
                                    ui.label(RichText::new(if en { "Tags" } else { "Метки" }).color(ink.muted));
                                    ui.add(egui::TextEdit::singleline(&mut s.edit_tags).hint_text("ops, disk").desired_width(ui.available_width().min(480.)).background_color(ink.field));
                                    ui.end_row();
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut e.favorite, if en { "Favorite" } else { "Избранное" });
                                    ui.checkbox(&mut e.pinned, if en { "Pinned" } else { "Закреплён" });
                                    ui.checkbox(&mut e.parameterized, if en { "Parameterized (@{name})" } else { "С параметрами (@{имя})" });
                                });
                                ui.add_space(4.);
                                reference::caption(ui, if en { "COMMAND · LITERAL UNLESS PARAMETERIZED MODE IS ENABLED" } else { "КОМАНДА · БУКВАЛЬНО, ЕСЛИ НЕ ВКЛЮЧЕНЫ ПАРАМЕТРЫ" });
                                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| shell_layouter(ui, buf.as_str(), wrap);
                                egui::ScrollArea::vertical().id_salt("snippets-page-editor").max_height(230.).show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut e.command)
                                            .code_editor()
                                            .desired_rows(8)
                                            .desired_width(f32::INFINITY)
                                            .background_color(ink.field)
                                            .layouter(&mut layouter),
                                    );
                                });
                                if e.parameterized {
                                    ui.label(RichText::new(if en { "Use @{name}; escape with @@{name}. Values are inserted verbatim. Check shell quoting." } else { "Используйте @{имя}; экранирование @@{имя}. Значения вставляются буквально. Проверьте кавычки." }).size(design::SMALL).color(ink.muted));
                                    let mut remove = None;
                                    for (i, p) in e.parameters.iter_mut().enumerate() {
                                        ui.push_id(i, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.add(egui::TextEdit::singleline(&mut p.name).hint_text("name").desired_width(100.).background_color(ink.field));
                                                ui.add(egui::TextEdit::singleline(&mut p.default).hint_text("default").desired_width(120.).background_color(ink.field));
                                                ui.checkbox(&mut p.optional, if en { "Optional" } else { "Необязательный" });
                                                if ui.small_button("×").clicked() { remove = Some(i); }
                                            });
                                        });
                                    }
                                    if let Some(i) = remove { e.parameters.remove(i); }
                                    if ui.small_button(if en { "+ Parameter" } else { "+ Параметр" }).clicked() {
                                        e.parameters.push(Default::default());
                                    }
                                    let mut preview = e.command.clone();
                                    for p in &e.parameters {
                                        preview = preview.replace(&format!("@{{{}}}", p.name), &p.default);
                                    }
                                    reference::caption(ui, if en { "PARAMETER PREVIEW (DEFAULTS)" } else { "ПРЕДПРОСМОТР (ЗНАЧЕНИЯ ПО УМОЛЧАНИЮ)" });
                                    Frame::NONE.fill(ink.field).stroke(Stroke::new(1., ink.border)).corner_radius(design::RADIUS_CONTROL).inner_margin(8).show(ui, |ui| {
                                        ui.label(RichText::new(preview).font(design::mono(11.5)).color(ink.accent));
                                    });
                                }
                                ui.add_space(6.);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                                    if ui.add(reference::primary_ui(ui, if en { "Save snippet" } else { "Сохранить" })).clicked() {
                                        e.tags = snippets::parse_tags(&s.edit_tags);
                                        match e.validate() {
                                            Ok(()) => {
                                                e.updated = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                                                if let Some(pos) = s.list.iter().position(|x| x.id == e.id) { s.list[pos] = e.clone(); } else { s.list.push(e.clone()); }
                                                save_list = true;
                                                s.message = if en { "Snippet saved".into() } else { "Сниппет сохранён".into() };
                                            }
                                            Err(err) => s.message = format!("Validation failed: {err}"),
                                        }
                                    }
                                    if ui.button(if en { "Copy" } else { "Копировать" }).clicked() { execute = Some((e.clone(), SnippetAction::Copy)); }
                                    if ui.button(if en { "Insert" } else { "Вставить" }).clicked() { execute = Some((e.clone(), SnippetAction::Insert)); }
                                    if ui.button(if en { "Run" } else { "Запустить" }).clicked() { execute = Some((e.clone(), SnippetAction::Run)); }
                                    if ui.button(if en { "Duplicate" } else { "Дублировать" }).clicked() { duplicate = Some(e.clone()); }
                                    if ui.button(RichText::new(if en { "Delete…" } else { "Удалить…" }).color(ink.danger)).clicked() { delete_id = Some(e.id); }
                                });
                            }
                        } else {
                            let selected = s.list.iter().find(|x| x.id == s.selected_id().unwrap_or(0)).cloned()
                                .or_else(|| s.order.first().and_then(|&i| s.list.get(i).cloned()));
                            if let Some(item) = selected {
                                s.selected = Some(item.id);
                                let _ = &s.selected;
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&item.name).font(design::display(20.)).color(ink.text));
                                    if item.favorite { design::badge(ui, "★", true); }
                                    if item.pinned { design::badge(ui, "◆", false); }
                                });
                                if !item.description.is_empty() {
                                    ui.label(RichText::new(&item.description).color(ink.muted));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if !item.folder.is_empty() { design::badge(ui, &item.folder, false); }
                                    for tag in &item.tags { design::badge(ui, &format!("#{tag}"), false); }
                                    design::badge(ui, if item.parameterized { if en { "PARAMETERIZED" } else { "С ПАРАМЕТРАМИ" } } else { if en { "LITERAL" } else { "БУКВАЛЬНЫЙ" } }, item.parameterized);
                                });
                                ui.add_space(6.);
                                Frame::NONE.fill(ink.field).stroke(Stroke::new(1., ink.border)).corner_radius(design::RADIUS_CONTROL).inner_margin(10).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(egui::Label::new(RichText::new(&item.command).font(design::mono(12.)).color(ink.text)).wrap().selectable(true));
                                });
                                if item.parameterized {
                                    let mut preview = item.command.clone();
                                    for p in &item.parameters { preview = preview.replace(&format!("@{{{}}}", p.name), &p.default); }
                                    reference::caption(ui, if en { "PARAMETER PREVIEW (DEFAULTS)" } else { "ПРЕДПРОСМОТР (ПО УМОЛЧАНИЮ)" });
                                    ui.label(RichText::new(preview).font(design::mono(11.5)).color(ink.accent));
                                }
                                ui.add_space(8.);
                                reference::actions(ui, |ui| {
                                    if ui.add(reference::primary_ui(ui, if en { "Run" } else { "Запустить" })).clicked() { execute = Some((item.clone(), SnippetAction::Run)); }
                                    if ui.button(if en { "Insert" } else { "Вставить" }).clicked() { execute = Some((item.clone(), SnippetAction::Insert)); }
                                    if ui.button(if en { "Copy" } else { "Копировать" }).clicked() { execute = Some((item.clone(), SnippetAction::Copy)); }
                                    if ui.button(if en { "Edit" } else { "Изменить" }).clicked() { s.editing = Some(item.clone()); s.edit_tags = item.tags.join(", "); }
                                    if ui.button(if en { "Duplicate" } else { "Дублировать" }).clicked() { duplicate = Some(item.clone()); }
                                    if ui.button(RichText::new(if en { "Delete…" } else { "Удалить…" }).color(ink.danger)).clicked() { delete_id = Some(item.id); }
                                });
                                ui.add_space(8.);
                                ui.separator();
                                reference::caption(ui, if en { "TERMINAL TARGET FOR INSERT / RUN" } else { "ЦЕЛЬ ТЕРМИНАЛА ДЛЯ ВСТАВКИ / ЗАПУСКА" });
                                let current = s.target.unwrap_or((self.current, self.tabs[self.current].active));
                                let label = pane_choices.iter().find(|(ti, pi, _)| (*ti, *pi) == current).map(|x| x.2.clone()).unwrap_or_default();
                                egui::ComboBox::from_id_salt("snippet-target")
                                    .width(ui.available_width().min(380.))
                                    .selected_text(label)
                                    .show_ui(ui, |ui| {
                                        for (ti, pi, text) in &pane_choices {
                                            ui.selectable_value(&mut s.target, Some((*ti, *pi)), text);
                                        }
                                    });
                                ui.label(RichText::new(if en { "Insert sends text without Enter. Run always asks for confirmation (and parameters, when present). Copy never touches the terminal." } else { "Вставка отправляет текст без Enter. Запуск всегда требует подтверждения (и параметров). Копирование не затрагивает терминал." }).size(design::SMALL).color(ink.subtle));
                            } else {
                                design::empty(ui, if en { "Select a snippet" } else { "Выберите сниппет" }, if en { "Pick a snippet on the left or create a new one." } else { "Выберите сниппет слева или создайте новый." });
                            }
                        }
                    });
                }
            });
            // Import / Export strip
            ui.add_space(8.);
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    reference::section(
                        ui,
                        if en {
                            "Import / Export"
                        } else {
                            "Импорт / Экспорт"
                        },
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut s.export_path)
                            .hint_text(if en {
                                "Export JSON path"
                            } else {
                                "Путь экспорта JSON"
                            })
                            .desired_width(200.)
                            .background_color(ink.field),
                    );
                    if ui
                        .button(if en {
                            "Export JSON"
                        } else {
                            "Экспорт JSON"
                        })
                        .clicked()
                        && !s.export_path.trim().is_empty()
                    {
                        match snippets::export_json(
                            &s.list,
                            std::path::Path::new(s.export_path.trim()),
                        ) {
                            Ok(()) => s.message = format!("Exported {}", s.export_path.trim()),
                            Err(e) => s.message = format!("Export failed: {e}"),
                        }
                    }
                    ui.separator();
                    ui.add(
                        egui::TextEdit::singleline(&mut s.import_path)
                            .hint_text(if en {
                                "Import JSON path"
                            } else {
                                "Путь импорта JSON"
                            })
                            .desired_width(200.)
                            .background_color(ink.field),
                    );
                    if ui
                        .button(if en {
                            "Import JSON"
                        } else {
                            "Импорт JSON"
                        })
                        .clicked()
                        && !s.import_path.trim().is_empty()
                    {
                        match snippets::import_json(std::path::Path::new(s.import_path.trim())) {
                            Ok((list, n)) => {
                                s.list = list;
                                s.filter = None;
                                s.message = format!("Imported {n} snippets");
                            }
                            Err(e) => s.message = format!("Import failed: {e}"),
                        }
                    }
                });
                if !s.message.is_empty() {
                    ui.label(
                        RichText::new(&s.message)
                            .size(design::SMALL)
                            .color(ink.live),
                    );
                }
            });
            if let Some(item) = duplicate {
                let mut copy = item.clone();
                copy.id = snippets::new_id(&s.list);
                copy.name.push_str(" copy");
                copy.pinned = false;
                s.list.push(copy);
                save_list = true;
            }
            if let Some(id) = delete_id {
                s.confirm_delete = Some(id);
            }
            if let Some(id) = s.confirm_delete {
                if let Some(yes) = confirm(
                    ui.ctx(),
                    ("snippet-page", id),
                    if en {
                        "Delete snippet?"
                    } else {
                        "Удалить сниппет?"
                    },
                    if en {
                        "The saved command will be removed."
                    } else {
                        "Сохранённая команда будет удалена."
                    },
                    if en { "Delete" } else { "Удалить" },
                ) {
                    s.confirm_delete = None;
                    if yes {
                        s.list.retain(|x| x.id != id);
                        save_list = true;
                    }
                }
            }
            if save_list {
                s.filter = None;
                snippets::save(&s.list)?;
            }
        }
        if let Some((snippet, action)) = execute {
            if let Some((ti, pi)) = self.extras.snippets.target {
                if ti < self.tabs.len() && pi < self.tabs[ti].panes.len() {
                    self.current = ti;
                    self.tabs[ti].active = pi;
                }
            }
            if let Err(e) = self.begin_snippet(ui.ctx(), snippet, action) {
                self.extras.snippets.message = e.to_string();
            }
        }
        let _ = self.snippet_pending_dialog(ui.ctx());
        Ok(())
    }

    pub(super) fn insert_snippet(&mut self, ctx: &egui::Context, s: Snippet) -> Result<()> {
        self.begin_snippet(ctx, s, SnippetAction::Insert)
    }
    fn begin_snippet(
        &mut self,
        ctx: &egui::Context,
        s: Snippet,
        action: SnippetAction,
    ) -> Result<()> {
        if s.parameterized || action == SnippetAction::Run {
            let pane = self.tab().pane().id;
            self.extras.snippets_open = true;
            self.extras.snippets.pending = Some(SnippetPending {
                pane,
                action,
                values: s.defaults(),
                stage: if s.parameterized {
                    PendingStage::Variables
                } else {
                    PendingStage::ConfirmRun
                },
                snippet: s,
            });
        } else {
            self.run_snippet_action(ctx, &s.command, action)?;
        }
        Ok(())
    }
    fn snippet_pending_dialog(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(mut pending) = self.extras.snippets.pending.take() else {
            return Ok(());
        };
        let vars = pending.stage == PendingStage::Variables;
        let mut proceed = false;
        let mut filled = String::new();
        let r = egui::Modal::new(egui::Id::unique(("snippet-confirm", vars))).show(ctx, |ui| {
            ui.set_width(480_f32.min(ctx.content_rect().width() - 60.));
            ui.heading(if vars {
                "Snippet parameters"
            } else {
                "Confirm execution"
            });
            ui.label(format!(
                "{} · pane #{}",
                self.tabs[self.current].name, pending.pane
            ));
            egui::ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.55)
                .show(ui, |ui| {
                    if vars {
                        for p in &pending.snippet.parameters {
                            ui.label(format!("{}  {}", p.name, p.description));
                            ui.text_edit_singleline(
                                pending.values.entry(p.name.clone()).or_default(),
                            );
                        }
                    }
                    ui.separator();
                    ui.monospace(
                        pending
                            .snippet
                            .expand(&pending.values, false)
                            .unwrap_or_default(),
                    );
                });
            match pending.snippet.expand(&pending.values, true) {
                Err(e) => {
                    ui.colored_label(Color32::LIGHT_RED, e.to_string());
                }
                Ok(command) => {
                    filled = command;
                    ui.horizontal(|ui| {
                        if ui.button("Cancel  Esc").clicked() {
                            ui.close();
                        }
                        if vars {
                            proceed = primary(ui, "Continue  ↵", false);
                        } else {
                            proceed = ui.button("Execute now").clicked();
                        }
                    });
                }
            }
        });
        if r.should_close() {
            return Ok(());
        }
        if proceed {
            ensure!(
                pending.pane == self.tab().pane().id,
                "Active terminal changed"
            );
            if vars && pending.action == SnippetAction::Run {
                pending.stage = PendingStage::ConfirmRun;
            } else {
                return self.run_snippet_action(ctx, &filled, pending.action);
            }
        }
        self.extras.snippets.pending = Some(pending);
        Ok(())
    }
    fn run_snippet_action(
        &mut self,
        ctx: &egui::Context,
        command: &str,
        action: SnippetAction,
    ) -> Result<()> {
        let msg = match action {
            SnippetAction::Copy => {
                ctx.copy_text(command.to_owned());
                "Copied to clipboard"
            }
            SnippetAction::Insert => {
                self.tab().pane().snippet_input(command, false)?;
                "Inserted into terminal"
            }
            SnippetAction::Run => {
                self.tab().pane().snippet_input(command, true)?;
                "Sent to terminal"
            }
        };
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.extras.snippets.message = msg.into();
        self.record_activity("snippet", "use", msg);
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

type DiagramBoxes<'a> = ((&'a str, String), (&'a str, String), (&'a str, String));
fn paint_tunnel_diagram(ui: &mut Ui, rule: &TunnelRule, gateway: &str, en: bool) {
    let ink = design::Ink::of(ui);
    let width = ui.available_width().max(260.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 108.), Sense::hover());
    let painter = ui.painter();
    let box_w = ((width - 84.) / 3.).clamp(92., 190.);
    let y = rect.top() + 18.;
    let h = 58.;
    let x1 = rect.left() + 4.;
    let x2 = rect.left() + (width - box_w) / 2.;
    let x3 = rect.right() - box_w - 4.;
    let draw_box = |r: egui::Rect, title: &str, detail: &str, accent: bool| {
        painter.rect_filled(
            r,
            design::RADIUS_CONTROL,
            if accent { ink.selected } else { ink.surface },
        );
        painter.rect_stroke(
            r,
            design::RADIUS_CONTROL,
            Stroke::new(
                1.,
                if accent {
                    ink.primary
                } else {
                    ink.border_strong
                },
            ),
            egui::StrokeKind::Inside,
        );
        painter.text(
            r.min + egui::vec2(8., 7.),
            Align2::LEFT_TOP,
            title,
            design::display(11.5),
            ink.text,
        );
        let mut job = egui::text::LayoutJob::simple(
            detail.to_owned(),
            design::mono(9.5),
            ink.muted,
            r.width() - 14.,
        );
        job.wrap = egui::text::TextWrapping::wrap_at_width(r.width() - 14.);
        let galley = painter.fonts_mut(|f| f.layout_job(job));
        painter.galley(r.min + egui::vec2(8., 26.), galley, ink.muted);
    };
    let loopback = if rule.loopback_bind() {
        "localhost only"
    } else {
        "all interfaces"
    };
    let loopback_ru = if rule.loopback_bind() {
        "только localhost"
    } else {
        "все интерфейсы"
    };
    match rule.kind {
        TunnelKind::Local => {
            let ((t1, d1), (t2, d2), (t3, d3)): DiagramBoxes = if en {
                (
                    ("This computer", format!("{}:{}", rule.bind, rule.listen)),
                    ("SSH gateway", format!("{gateway} · encrypted")),
                    (
                        "Server side",
                        format!("{}:{}", rule.dest_host, rule.dest_port),
                    ),
                )
            } else {
                (
                    ("Этот компьютер", format!("{}:{}", rule.bind, rule.listen)),
                    ("SSH-шлюз", format!("{gateway} · шифрование")),
                    (
                        "Сторона сервера",
                        format!("{}:{}", rule.dest_host, rule.dest_port),
                    ),
                )
            };
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x1, y), egui::vec2(box_w, h)),
                t1,
                &d1,
                true,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x2, y), egui::vec2(box_w, h)),
                t2,
                &d2,
                false,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x3, y), egui::vec2(box_w, h)),
                t3,
                &d3,
                false,
            );
            let cy = y + h / 2.;
            planner_arrows(painter, x1 + box_w, x2, cy, ink.accent);
            planner_arrows(painter, x2 + box_w, x3, cy, ink.accent);
            painter.text(
                egui::pos2(rect.left() + 4., rect.bottom() - 20.),
                Align2::LEFT_TOP,
                if en {
                    "127.0.0.1 = this PC"
                } else {
                    "127.0.0.1 = этот ПК"
                },
                design::mono(9.),
                ink.subtle,
            );
            painter.text(
                egui::pos2(rect.right() - 4., rect.bottom() - 20.),
                Align2::RIGHT_TOP,
                if en {
                    "127.0.0.1 = server"
                } else {
                    "127.0.0.1 = сервер"
                },
                design::mono(9.),
                ink.subtle,
            );
        }
        TunnelKind::Remote => {
            let ((t1, d1), (t2, d2), (t3, d3)): DiagramBoxes = if en {
                (
                    (
                        "Server side",
                        format!("{}:{} ({})", rule.bind, rule.listen, loopback),
                    ),
                    ("SSH gateway", format!("{gateway} · reverse")),
                    (
                        "This computer",
                        format!("{}:{}", rule.dest_host, rule.dest_port),
                    ),
                )
            } else {
                (
                    (
                        "Сторона сервера",
                        format!("{}:{} ({})", rule.bind, rule.listen, loopback_ru),
                    ),
                    ("SSH-шлюз", format!("{gateway} · обратный")),
                    (
                        "Этот компьютер",
                        format!("{}:{}", rule.dest_host, rule.dest_port),
                    ),
                )
            };
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x3, y), egui::vec2(box_w, h)),
                t1,
                &d1,
                true,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x2, y), egui::vec2(box_w, h)),
                t2,
                &d2,
                false,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x1, y), egui::vec2(box_w, h)),
                t3,
                &d3,
                false,
            );
            let cy = y + h / 2.;
            planner_arrows(painter, x3, x2 + box_w, cy, ink.accent);
            planner_arrows(painter, x2, x1 + box_w, cy, ink.accent);
            painter.text(
                egui::pos2(rect.left() + 4., rect.bottom() - 20.),
                Align2::LEFT_TOP,
                if en {
                    "Remote clients → server listener"
                } else {
                    "Клиенты → слушатель сервера"
                },
                design::mono(9.),
                ink.subtle,
            );
        }
        TunnelKind::Socks => {
            let ((t1, d1), (t2, d2), (t3, d3)): DiagramBoxes = if en {
                (
                    ("Local applications", "socks5h://…".into()),
                    (
                        "SOCKS5 proxy",
                        format!("{}:{} ({})", rule.bind, rule.listen, loopback),
                    ),
                    ("SSH gateway", format!("{gateway} → destinations")),
                )
            } else {
                (
                    ("Локальные приложения", "socks5h://…".into()),
                    (
                        "SOCKS5-прокси",
                        format!("{}:{} ({})", rule.bind, rule.listen, loopback_ru),
                    ),
                    ("SSH-шлюз", format!("{gateway} → назначения")),
                )
            };
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x1, y), egui::vec2(box_w, h)),
                t1,
                &d1,
                true,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x2, y), egui::vec2(box_w, h)),
                t2,
                &d2,
                false,
            );
            draw_box(
                egui::Rect::from_min_size(egui::pos2(x3, y), egui::vec2(box_w, h)),
                t3,
                &d3,
                false,
            );
            let cy = y + h / 2.;
            planner_arrows(painter, x1 + box_w, x2, cy, ink.accent);
            planner_arrows(painter, x2 + box_w, x3, cy, ink.accent);
            painter.text(
                egui::pos2(rect.left() + 4., rect.bottom() - 20.),
                Align2::LEFT_TOP,
                if en {
                    "Apps must be configured explicitly"
                } else {
                    "Приложения настраиваются явно"
                },
                design::mono(9.),
                ink.subtle,
            );
        }
    }
}
fn planner_arrows(painter: &egui::Painter, from: f32, to: f32, cy: f32, color: Color32) {
    painter.line_segment(
        [egui::pos2(from, cy), egui::pos2(to, cy)],
        Stroke::new(1.6, color),
    );
    let dir = if to > from { 1. } else { -1. };
    painter.line_segment(
        [egui::pos2(to, cy), egui::pos2(to - 6. * dir, cy - 4.)],
        Stroke::new(1.6, color),
    );
    painter.line_segment(
        [egui::pos2(to, cy), egui::pos2(to - 6. * dir, cy + 4.)],
        Stroke::new(1.6, color),
    );
}

impl TerminalApp {
    pub(super) fn keys_ui(&mut self, ui: &mut Ui) -> Result<()> {
        if !self.extras.keys.loaded {
            self.extras.keys.list = sshkeys::load()?;
            self.extras.keys.loaded = true;
        }
        let hosts = self.extras.host_options.clone();
        let k = &mut self.extras.keys;
        if let Some(rx) = &k.worker {
            match rx.try_recv() {
                Ok(result) => {
                    k.worker = None;
                    k.list = sshkeys::load()?;
                    match result {
                        Ok(text) => {
                            k.message.clear();
                            k.result = text;
                        }
                        Err(e) => k.message = format!("{e:#}"),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    k.message = "Operation interrupted".into();
                    k.worker = None;
                }
                _ => {
                    ui.spinner();
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        let mut action: Option<(u8, u64)> = None; // 0 copy pub, 1 export pub, 2 export priv, 3 delete, 4 deploy
        use KeyView::*;
        let en = self.extras.prefs.appearance.english;
        let tr = |en_text: &'static str, ru: &'static str| if en { en_text } else { ru };
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Generate, tr("Generate key", "Создать ключ")),
                (Import, tr("Import key", "Импорт ключа")),
            ] {
                let b = if mode == Generate {
                    reference::primary_ui(ui, label)
                } else {
                    egui::Button::new(label)
                };
                if ui.add_enabled(k.worker.is_none(), b).clicked() && k.view != mode {
                    k.selected = None;
                    k.view = mode;
                    k.name.clear();
                    k.folder.clear();
                    k.passphrase.clear();
                    k.clipboard.clear();
                    k.private_path.clear();
                    k.message.clear();
                    k.result.clear();
                    k.confirm_private_export = false;
                    k.public_export = false;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(tr("OpenSSH identities", "Идентификаторы OpenSSH"))
                    .on_hover_text(tr(
                        "Keys stored in ~/.ssh are listed in the host editor.",
                        "Ключи из ~/.ssh доступны в редакторе узла.",
                    ))
                    .clicked()
                {
                    k.view = Generate;
                    k.message = tr(
                        "OpenSSH identities are read from ~/.ssh when a host is edited or a file is imported.",
                        "Идентификаторы OpenSSH читаются из ~/.ssh при редактировании узла или импорте файла.",
                    )
                    .into();
                }
            });
        });
        ui.add_space(10.);
        reference::pair(ui, 0.39, |ui, right| {
            if !right {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.label(
                        RichText::new(tr("Identities", "Ключи"))
                            .size(design::SECTION)
                            .strong(),
                    );
                    reference::caption(ui, &format!("{}", k.list.len()));
                    ui.add_space(6.);
                    ui.add(
                        egui::TextEdit::singleline(&mut k.search)
                            .desired_width(f32::INFINITY)
                            .hint_text(tr(
                                "Name, folder or fingerprint",
                                "Имя, папка или отпечаток",
                            )),
                    );
                    if k.list.is_empty() {
                        ui.add_space(12.);
                        ui.weak(tr(
                            "Your saved keys will appear here.",
                            "Здесь будут сохранённые ключи.",
                        ));
                    }
                    let query = k.search.to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt("keys-list")
                        .max_height(ui.available_height().clamp(170., 600.))
                        .show(ui, |ui| {
                            for rec in &k.list {
                                if !query.is_empty()
                                    && !format!("{} {} {}", rec.name, rec.folder, rec.fingerprint)
                                        .to_lowercase()
                                        .contains(&query)
                                {
                                    continue;
                                }
                                let title = format!(
                                    "{}{}",
                                    if rec.favorite { "★  " } else { "" },
                                    rec.name
                                );
                                let detail = format!(
                                    "{}   ·   {}",
                                    rec.key_type,
                                    if rec.private_path.is_empty() {
                                        tr("Public only", "Открытый")
                                    } else if rec.encrypted {
                                        tr("Encrypted", "Зашифрован")
                                    } else {
                                        tr("Private key", "Закрытый")
                                    }
                                );
                                let r =
                                    reference::row(ui, k.selected == Some(rec.id), &title, &detail);
                                if r.clicked() {
                                    k.selected = Some(rec.id);
                                    k.view = Inspect;
                                    k.confirm_private_export = false;
                                    k.public_export = false;
                                    k.name = rec.name.clone();
                                    k.folder = rec.folder.clone();
                                    k.passphrase.clear();
                                    k.clipboard.clear();
                                    k.message.clear();
                                    k.result.clear();
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Copy public key").clicked() {
                                        action = Some((0, rec.id));
                                        ui.close();
                                    }
                                    if ui.button("Delete…").clicked() {
                                        k.delete_id = Some(rec.id);
                                        ui.close();
                                    }
                                });
                            }
                        });
                });
                return;
            }
            reference::panel(ui, true).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            reference::form(ui, 560., |ui| {
            if matches!(k.view, Generate | Import) {
                let gen_key = k.view == Generate;
                reference::section(
                    ui,
                    if gen_key {
                        tr("Generate a key pair", "Создать пару ключей")
                    } else {
                        tr("Import an identity", "Импорт ключа")
                    },
                );
                ui.weak(if gen_key {
                    tr(
                        "Protect the private key with a passphrase.",
                        "Парольная фраза защищает закрытый ключ.",
                    )
                } else {
                    tr(
                        "Reference a private key or a public .pub file in place.",
                        "Укажите путь к закрытому ключу или файлу .pub.",
                    )
                });
                reference::field(ui, tr("Name", "Имя"), &mut k.name, false);
                reference::field(ui, tr("Folder", "Папка"), &mut k.folder, false);
                if gen_key {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut k.rsa, false, "Ed25519");
                        ui.selectable_value(&mut k.rsa, true, "RSA");
                        if k.rsa {
                            ui.checkbox(&mut k.rsa4096, "4096 bits");
                        }
                    });
                    reference::field(
                        ui,
                        tr("Passphrase (optional)", "Парольная фраза (необязательно)"),
                        &mut k.passphrase,
                        true,
                    );
                    let rsa = k.rsa;
                    let label = if !rsa {
                        "Generate Ed25519"
                    } else if k.rsa4096 {
                        "Generate RSA 4096"
                    } else {
                        "Generate RSA 3072"
                    };
                    reference::actions(ui, |ui| {
                        if ui
                            .add_enabled(k.worker.is_none(), reference::primary_ui(ui, label))
                            .clicked()
                        {
                            let name = if k.name.trim().is_empty() {
                                if rsa {
                                    "id_rsa".to_owned()
                                } else {
                                    "id_ed25519".to_owned()
                                }
                            } else {
                                k.name.clone()
                            };
                            let phrase = std::mem::take(&mut k.passphrase);
                            let bits = if k.rsa4096 { 4096 } else { 3072 };
                            let folder = k.folder.clone();
                            k.start(move || {
                                let path = xterm_core::platform::config_root()?.join("ssh-keys");
                                let rec = sshkeys::generate(&path, &name, rsa, bits, &phrase, &folder)?;
                                Ok(format!(
                                    "Generated {} · {}\n{}",
                                    rec.name,
                                    rec.fingerprint,
                                    rec.public_key()?
                                ))
                            });
                        }
                        if ui
                            .add_enabled(k.worker.is_none(), egui::Button::new(tr("Cancel", "Отмена")))
                            .clicked()
                        {
                            k.view = Inspect;
                            k.passphrase.clear();
                            k.message.clear();
                        }
                    });
                } else {
                    reference::field(
                        ui,
                        tr("Key file path", "Путь к ключу"),
                        &mut k.private_path,
                        false,
                    );
                    reference::actions(ui, |ui| {
                        if ui
                            .add_enabled(
                                k.worker.is_none(),
                                reference::primary_ui(ui, tr("Import key file", "Импортировать ключ")),
                            )
                            .clicked()
                        {
                            let (name, path, folder) =
                                (k.name.clone(), k.private_path.clone(), k.folder.clone());
                            k.start(move || {
                                let rec = sshkeys::import_path(
                                    &name,
                                    std::path::Path::new(path.trim()),
                                    &folder,
                                )?;
                                Ok(format!("Imported {} · {}", rec.name, rec.fingerprint))
                            });
                        }
                        if ui
                            .add_enabled(k.worker.is_none(), egui::Button::new(tr("Cancel", "Отмена")))
                            .clicked()
                        {
                            k.view = Inspect;
                            k.private_path.clear();
                            k.message.clear();
                        }
                    });
                    ui.add_space(10.);
                    ui.separator();
                    ui.add_space(6.);
                    ui.collapsing("Import from clipboard",|ui|{
                    ui.label("Set a name, then paste one OpenSSH key below. Private keys retain their original encryption.");
                    ui.add(egui::TextEdit::multiline(&mut k.clipboard).password(true).desired_width(f32::INFINITY).desired_rows(3));
                    ui.horizontal_wrapped(|ui|{
                        for (title,private) in [("Import private",true),("Import public",false)]{
                            if ui.add_enabled(k.worker.is_none(),egui::Button::new(title)).clicked(){
                                let name=k.name.clone();let material=std::mem::take(&mut k.clipboard);let folder=k.folder.clone();
                                k.start(move||{let rec=sshkeys::import_text(&name,&material,&folder,private)?; Ok(format!("Imported {} · {}",rec.name,rec.fingerprint))});
                            }
                        }
                    });
                });
                }
            } else if let Some(rec) = k.selected_record().cloned() {
                reference::section(ui, &rec.name);
                ui.colored_label(
                    reference::blue(ui),
                    format!(
                        "{}   /   {}",
                        rec.key_type,
                        if rec.private_path.is_empty() {
                            "Public only"
                        } else if rec.encrypted {
                            "Encrypted private key"
                        } else {
                            "Private key"
                        }
                    ),
                );
                reference::tabs(
                    ui,
                    &mut k.view,
                    &[
                        (Inspect, tr("Details", "Сведения")),
                        (Deploy, tr("Deploy", "Установка")),
                        (Export, tr("Export", "Экспорт")),
                    ],
                );
                ui.add_space(10.);
                match k.view {
                    Inspect => {
                        reference::property(ui, tr("Fingerprint", "Отпечаток"), &rec.fingerprint, true);
                        ui.add_space(4.);
                        let associated = sshkeys::associated_hosts(&rec, &hosts);
                        reference::property(
                            ui,
                            tr("Linked hosts", "Связанные узлы"),
                            &if associated.is_empty() {
                                tr("None", "Нет").to_string()
                            } else {
                                associated.join(", ")
                            },
                            false,
                        );
                        ui.add_space(10.);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(tr("Copy public key", "Скопировать открытый ключ"))
                                .clicked()
                            {
                                action = Some((0, rec.id));
                            }
                            if ui
                                .button(if rec.favorite {
                                    "★ Unfavorite"
                                } else {
                                    "☆ Favorite"
                                })
                                .clicked()
                            {
                                action = Some((6, rec.id));
                            }
                        });
                        ui.add_space(6.);
                        ui.collapsing("Public key", |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(rec.public_key().unwrap_or_default())
                                        .monospace()
                                        .size(design::SMALL),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                        ui.collapsing(
                            tr("Edit name and folder", "Изменить имя и папку"),
                            |ui| {
                                reference::field(ui, "Name", &mut k.name, false);
                                reference::field(ui, "Folder", &mut k.folder, false);
                                if ui.button("Save changes").clicked() {
                                    action = Some((5, rec.id));
                                }
                            },
                        );
                        ui.add_space(8.);
                        ui.separator();
                        ui.add_space(6.);
                        if ui
                            .button(RichText::new("Remove…").color(design::Ink::of(ui).danger))
                            .on_hover_text(tr(
                                "Delete the saved key metadata after confirmation",
                                "Удалить сохранённые данные ключа после подтверждения",
                            ))
                            .clicked()
                        {
                            k.delete_id = Some(rec.id);
                        }
                    }
                    Export => {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Copy public key").clicked() {
                                if let Some(rec) = k.selected_record() {
                                    action = Some((0, rec.id));
                                }
                            }
                            if ui.button("Export public…").clicked() {
                                k.public_export = true;
                            }
                            if ui
                                .add_enabled(
                                    k.selected_record()
                                        .is_some_and(|r| !r.private_path.is_empty()),
                                    egui::Button::new("Export private…"),
                                )
                                .clicked()
                                && k.selected_record().is_some()
                            {
                                k.confirm_private_export = true;
                                k.delete_id = None;
                            }
                        });
                        if k.public_export {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut k.export_public_path)
                                        .hint_text("New public key file")
                                        .desired_width(220.),
                                );
                                if ui.button("Export").clicked() {
                                    if let Some(rec) = k.selected_record() {
                                        action = Some((1, rec.id));
                                    }
                                    k.public_export = false;
                                }
                                if ui.button("Cancel").clicked() {
                                    k.public_export = false;
                                }
                            });
                        }
                        if k.confirm_private_export {
                            ui.colored_label(Color32::LIGHT_RED, "Export private key in plain/encrypted original form? Store the destination securely.");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut k.export_private_path)
                                        .hint_text("Destination path")
                                        .desired_width(240.),
                                );
                                if ui.button("Confirm export").clicked() {
                                    if let Some(rec) = k.selected_record() {
                                        action = Some((2, rec.id));
                                    }
                                    k.confirm_private_export = false;
                                }
                                if ui.button("Cancel").clicked() {
                                    k.confirm_private_export = false;
                                }
                            });
                        }
                    }
                    Deploy => {
                        ui.label(tr(
                            "Install the public key on a saved host",
                            "Установить открытый ключ на узел",
                        ));
                        let selected = k.host_choice.or_else(|| hosts.first().map(|h| h.id));
                        egui::ComboBox::from_id_salt("key-deploy-host")
                            .selected_text(
                                hosts
                                    .iter()
                                    .find(|h| Some(h.id) == selected)
                                    .map(|h| format!("{} ({}@{})", h.name, h.user, h.host))
                                    .unwrap_or_else(|| "Select saved host".into()),
                            )
                            .show_ui(ui, |ui| {
                                for h in hosts.iter() {
                                    ui.selectable_value(
                                        &mut k.host_choice,
                                        Some(h.id),
                                        format!("{} ({}@{})", h.name, h.user, h.host),
                                    );
                                }
                            });
                        if ui
                            .add_enabled(
                                k.worker.is_none()
                                    && k.selected_record().is_some()
                                    && selected.is_some(),
                                reference::primary_ui(ui, "Deploy and verify key"),
                            )
                            .clicked()
                        {
                            if let (Some(rec), Some(hid)) = (k.selected_record(), selected) {
                                k.deploy_key = Some(rec.id);
                                action = Some((4, hid));
                            }
                        }
                    }
                    _ => {}
                }
            } else {
                reference::section(ui, tr("SSH identity", "Ключ SSH"));
                ui.weak(tr("Select an identity to view its fingerprint, export it or deploy its public key.","Выберите ключ для просмотра, экспорта или установки."));
                ui.separator();
                ui.label(tr("Generate", "Создать"));
                ui.weak(tr(
                    "Create a new Ed25519 or RSA key pair.",
                    "Создайте пару ключей Ed25519 или RSA.",
                ));
                ui.label(tr("Import", "Импорт"));
                ui.weak(tr(
                    "Use an existing key file or paste OpenSSH key material.",
                    "Укажите файл или вставьте ключ OpenSSH.",
                ));
            }
            if !k.result.is_empty() {
                ui.colored_label(
                    design::Ink::of(ui).accent,
                    k.result.lines().next().unwrap_or(""),
                );
                ui.collapsing("Details", |ui| {
                    ui.add(egui::Label::new(&k.result).selectable(true).wrap());
                });
            }
            if !k.message.is_empty() {
                ui.label(&k.message);
            }
            });
            });
        });
        if let Some(id) = k.delete_id {
            if let Some(yes) = confirm(
                ui.ctx(),
                ("key", id),
                "Remove identity?",
                "Referenced key files will be kept.",
                "Remove",
            ) {
                k.delete_id = None;
                if yes {
                    action = Some((3, id));
                }
            }
        }

        if let Some((code, id)) = action {
            let rec = k.list.iter().find(|r| r.id == id).cloned();
            match code {
                5 | 6 => {
                    let mut list = sshkeys::load()?;
                    if let Some(rec) = list.iter_mut().find(|r| r.id == id) {
                        if code == 5 {
                            rec.name = k.name.trim().to_owned();
                            rec.folder = k.folder.trim().to_owned();
                            rec.validate()?;
                        } else {
                            rec.favorite ^= true;
                        }
                        sshkeys::save(&list)?;
                        k.list = list;
                        k.message = "Identity updated".into();
                    }
                }
                0 => {
                    if let Some(rec) = rec {
                        let pubk = rec.public_key()?;
                        ui.ctx().copy_text(pubk);
                        self.extras.keys.message = "Public key copied".into();
                    }
                }
                1 => {
                    if let Some(rec) = rec {
                        let dest = std::path::PathBuf::from(&self.extras.keys.export_public_path);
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
                            let host_id = host.id;
                            self.extras.keys.start(move || {
                                sshkeys::deploy_public_key(&crate::ssh::find(host_id)?, &rec)
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        Ok(())
    }
    pub(super) fn tunnels_ui(&mut self, ui: &mut Ui) -> Result<()> {
        self.extras.tunnels.refresh(ui.ctx())?;
        let hosts = self.extras.host_options.clone();
        let activity = self.extras.prefs.activity.clone();
        let t = &mut self.extras.tunnels;
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        let ink = design::Ink::of(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            ui.add(
                egui::TextEdit::singleline(&mut t.search)
                    .hint_text("Search name, host or group")
                    .desired_width(260.)
                    .background_color(ink.field)
                    .margin(egui::Margin::symmetric(10, 7)),
            );
            let en = self.extras.prefs.appearance.english;
            reference::tabs(
                ui,
                &mut t.guided,
                &[
                    (true, if en { "Guided" } else { "Мастер" }),
                    (
                        false,
                        if en {
                            "Advanced"
                        } else {
                            "Расширенный"
                        },
                    ),
                ],
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        t.editing,
                        egui::Button::new(
                            RichText::new(if en { "Save" } else { "Сохранить" }).color(ink.text),
                        ),
                    )
                    .clicked()
                {
                    t.error.clear();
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
                if ui
                    .add(reference::primary_ui(ui, "+ New tunnel"))
                    .on_hover_text("Create a local, remote or SOCKS5 forwarding rule")
                    .clicked()
                {
                    t.error.clear();
                    let host = hosts.first().map(|h| h.id).unwrap_or(0);
                    t.draft = TunnelRule::new(host, t.list.len() + 1);
                    t.editing = true;
                }
            });
        });
        ui.add_space(10.);
        let list_snapshot = &t.list;
        let query = t.search.to_lowercase();
        let mut pending: Option<(u8, u64, String)> = None;
        let mut remove: Option<u64> = None;
        reference::pair(ui, 0.52, |ui, right| {
            if !right {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        reference::section(ui, if self.extras.prefs.appearance.english {
                            "Forwarding rules"
                        } else {
                            "Правила проброса"
                        });
                        ui.label(
                            RichText::new(format!("{}", list_snapshot.len()))
                                .font(design::mono(11.))
                                .color(ink.subtle),
                        );
                    });
                    ui.add_space(6.);
                    if list_snapshot.is_empty() {
                        design::empty(
                            ui,
                            if self.extras.prefs.appearance.english {
                                "No forwarding rules"
                            } else {
                                "Нет правил проброса"
                            },
                            if self.extras.prefs.appearance.english {
                                "Create a local (-L), remote (-R) or SOCKS5 (-D) tunnel bound to a saved SSH host."
                            } else {
                                "Создайте локальный (-L), удалённый (-R) или SOCKS5 (-D) туннель для сохранённого SSH-хоста."
                            },
                        );
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("tunnel-list")
                        .max_height(330.)
                        .show(ui, |ui| {
                            for rule in list_snapshot {
                                let host = hosts
                                    .iter()
                                    .find(|h| h.id == rule.host_id)
                                    .map(|h| h.name.clone())
                                    .unwrap_or_else(|| "missing host".into());
                                if !query.is_empty()
                                    && !format!("{} {} {} {}", rule.name, rule.group, rule.summary(), host)
                                        .to_lowercase()
                                        .contains(&query)
                                {
                                    continue;
                                }
                                let rt = t.running.get(&rule.id);
                                ui.push_id(rule.id, |ui| {
                                    Frame::NONE
                                        .fill(ink.surface)
                                        .stroke(Stroke::new(1., ink.border))
                                        .corner_radius(design::RADIUS)
                                        .inner_margin(10)
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let active =
                                                    rt.is_some_and(|r| r.wanted && r.last_error.is_none());
                                                let (dot, _) = ui.allocate_exact_size(
                                                    egui::vec2(8., 8.),
                                                    Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    dot.center(),
                                                    3.5,
                                                    if active {
                                                        ink.live
                                                    } else if rt.is_some_and(|r| r.retry_at.is_some()) {
                                                        ink.warn
                                                    } else {
                                                        ink.subtle
                                                    },
                                                );
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 0.;
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(format!(
                                                                    "{}{} {}",
                                                                    if rule.favorite {
                                                                        "★ "
                                                                    } else {
                                                                        ""
                                                                    },
                                                                    rule.name,
                                                                    if t.draft.id == rule.id
                                                                        && t.editing
                                                                    {
                                                                        "  · editing"
                                                                    } else {
                                                                        ""
                                                                    }
                                                                ))
                                                                .font(design::display(14.))
                                                                .color(ink.text),
                                                            )
                                                            .frame(false),
                                                        )
                                                        .on_hover_text(format!(
                                                            "Host: {host} · group: {}",
                                                            if rule.group.is_empty() {
                                                                "-"
                                                            } else {
                                                                &rule.group
                                                            }
                                                        ))
                                                        .clicked()
                                                    {
                                                        t.draft = rule.clone();
                                                        t.editing = true;
                                                    }
                                                    ui.label(
                                                        RichText::new(rule.summary())
                                                            .font(design::mono(10.5))
                                                            .color(ink.subtle),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if active {
                                                            if ui
                                                                .add(egui::Button::new(
                                                                    RichText::new("Stop")
                                                                        .size(design::SMALL)
                                                                        .color(ink.danger),
                                                                ))
                                                                .clicked()
                                                            {
                                                                pending =
                                                                    Some((1, rule.id, String::new()));
                                                            }
                                                            if ui
                                                                .add(egui::Button::new(
                                                                    RichText::new("Restart")
                                                                        .size(design::SMALL),
                                                                ))
                                                                .clicked()
                                                            {
                                                                pending =
                                                                    Some((3, rule.id, String::new()));
                                                            }
                                                        } else if rt.is_some_and(|r| r.retry_at.is_some()) {
                                                            ui.label(
                                                                RichText::new("↻")
                                                                    .size(design::META)
                                                                    .color(ink.warn),
                                                            );
                                                            if ui
                                                                .add(egui::Button::new(
                                                                    RichText::new("Cancel")
                                                                        .size(design::SMALL),
                                                                ))
                                                                .clicked()
                                                            {
                                                                pending =
                                                                    Some((1, rule.id, String::new()));
                                                            }
                                                        } else if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(
                                                                        if self.extras.prefs.appearance.english {
                                                                            "Start"
                                                                        } else {
                                                                            "Запустить"
                                                                        },
                                                                    )
                                                                    .size(design::SMALL)
                                                                    .color(ink.link),
                                                                )
                                                                .fill(ink.selected),
                                                            )
                                                            .clicked()
                                                        {
                                                            if rule.loopback_bind() {
                                                                pending = Some((0, rule.id, String::new()));
                                                            } else {
                                                                t.confirm_expose = Some(rule.id);
                                                            }
                                                        }
                                                        if ui
                                                            .add(egui::Button::new(
                                                                RichText::new("Dup")
                                                                    .size(design::SMALL),
                                                            ))
                                                            .on_hover_text("Duplicate")
                                                            .clicked()
                                                        {
                                                            pending = Some((2, rule.id, String::new()));
                                                        }
                                                        if ui
                                                            .add(egui::Button::new(
                                                                RichText::new("×").size(design::META),
                                                            ))
                                                            .on_hover_text("Delete…")
                                                            .clicked()
                                                        {
                                                            t.deleting = Some(rule.id);
                                                        }
                                                    },
                                                );
                                            });
                                            if let Some(err) = rt.and_then(|r| r.last_error.as_ref()) {
                                                ui.colored_label(ink.danger, err);
                                            }
                                        });
                                    ui.add_space(6.);
                                    if t.deleting == Some(rule.id) {
                                        if let Some(yes) = confirm(
                                            ui.ctx(),
                                            ("tunnel", rule.id),
                                            "Remove tunnel?",
                                            &rule.summary(),
                                            "Stop and remove",
                                        ) {
                                            t.deleting = None;
                                            if yes {
                                                remove = Some(rule.id);
                                            }
                                        }
                                    }
                                });
                            }
                        });
                });
            } else if t.editing {
                let en = self.extras.prefs.appearance.english;
                let mut copy_command: Option<String> = None;
                let mut port_check_out: Option<(String, bool)> = None;
                let mut test_result: Option<(String, bool)> = None;
                reference::panel(ui, true).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(
                        ui,
                        if t.guided {
                            if en { "Guided tunnel setup" } else { "Мастер туннеля" }
                        } else if en {
                            "Tunnel editor"
                        } else {
                            "Редактор туннеля"
                        },
                    );
                    ui.add_space(8.);
                    let rule = &mut t.draft;
                    // Scenario selector / guided defaults.
                    if t.guided {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                            for (kind, title, sub) in [
                                (
                                    TunnelKind::Local,
                                    if en { "Local forwarding" } else { "Локальный проброс" },
                                    if en { "Reach a server-side app from this PC" } else { "Доступ к приложению сервера с этого ПК" },
                                ),
                                (
                                    TunnelKind::Remote,
                                    if en { "Remote forwarding" } else { "Удалённый проброс" },
                                    if en { "Expose a local app on the SSH server" } else { "Открыть локальное приложение на сервере" },
                                ),
                                (
                                    TunnelKind::Socks,
                                    if en { "Dynamic SOCKS5" } else { "Динамический SOCKS5" },
                                    if en { "Use the SSH server as a local proxy" } else { "Использовать сервер как локальный прокси" },
                                ),
                            ] {
                                let active = rule.kind == kind;
                                let text = format!("{title}\n{sub}");
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(text).size(design::SMALL))
                                            .fill(if active { ink.selected } else { ink.control })
                                            .stroke(Stroke::new(
                                                if active { 1.5 } else { 1. },
                                                if active { ink.primary } else { ink.border },
                                            ))
                                            .min_size(egui::vec2(180., 46.)),
                                    )
                                    .clicked()
                                    && !active
                                {
                                    rule.kind = kind;
                                    match kind {
                                        TunnelKind::Local => {
                                            rule.bind = "127.0.0.1".into();
                                            if rule.listen == 0 || rule.listen == 1080 { rule.listen = 18080; }
                                            if rule.dest_host.is_empty() { rule.dest_host = "127.0.0.1".into(); }
                                            if rule.dest_port == 0 { rule.dest_port = 8080; }
                                        }
                                        TunnelKind::Remote => {
                                            rule.bind = "127.0.0.1".into();
                                            if rule.listen == 0 || rule.listen == 18080 { rule.listen = 13000; }
                                            rule.dest_host = "127.0.0.1".into();
                                            rule.dest_port = 3000;
                                        }
                                        TunnelKind::Socks => {
                                            rule.bind = "127.0.0.1".into();
                                            if rule.listen == 0 || rule.listen == 13000 { rule.listen = 1080; }
                                        }
                                    }
                                }
                            }
                        });
                        ui.add_space(8.);
                    }
                    // Dynamic diagram explaining the direction of 127.0.0.1.
                    let gateway = hosts
                        .iter()
                        .find(|h| h.id == rule.host_id)
                        .map(|h| h.name.clone())
                        .unwrap_or_else(|| if en { "SSH gateway" } else { "SSH-шлюз" }.into());
                    paint_tunnel_diagram(ui, rule, &gateway, en);
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10., 6.);
                        ui.vertical(|ui| {
                            ui.set_width(220.);
                            reference::field(ui, if en { "Rule name" } else { "Название правила" }, &mut rule.name, false);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(220.);
                            reference::caption(ui, if en { "SSH GATEWAY" } else { "SSH-ШЛЮЗ" });
                            egui::ComboBox::from_id_salt("tunnel-host")
                                .width(220.)
                                .selected_text(gateway.clone())
                                .show_ui(ui, |ui| {
                                    for h in hosts.iter() {
                                        ui.selectable_value(&mut rule.host_id, h.id, &h.name);
                                    }
                                });
                        });
                    });
                    ui.add_space(6.);
                    match rule.kind {
                        TunnelKind::Local => {
                            ui.label(RichText::new(if en {
                                "1 · Local endpoint on this computer — applications connect here."
                            } else {
                                "1 · Локальная точка на этом компьютере — сюда подключаются приложения."
                            }).size(design::SMALL).color(ink.muted));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.set_width(180.);
                                    reference::field(ui, if en { "Local bind address" } else { "Локальный адрес" }, &mut rule.bind, false);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(130.);
                                    reference::caption(ui, if en { "LOCAL PORT" } else { "ЛОКАЛЬНЫЙ ПОРТ" });
                                    ui.add(egui::DragValue::new(&mut rule.listen).range(1..=65535));
                                });
                            });
                            ui.add_space(4.);
                            ui.label(RichText::new(if en {
                                "2 · Remote destination — 127.0.0.1 is interpreted on the SSH server side."
                            } else {
                                "2 · Удалённая цель — адрес 127.0.0.1 понимается на стороне SSH-сервера."
                            }).size(design::SMALL).color(ink.muted));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.set_width(180.);
                                    reference::field(ui, if en { "Destination host (server side)" } else { "Хост назначения (на сервере)" }, &mut rule.dest_host, false);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(130.);
                                    reference::caption(ui, if en { "DESTINATION PORT" } else { "ПОРТ НАЗНАЧЕНИЯ" });
                                    ui.add(egui::DragValue::new(&mut rule.dest_port).range(1..=65535));
                                });
                            });
                        }
                        TunnelKind::Remote => {
                            ui.label(RichText::new(if en {
                                "1 · Server-side listener — 127.0.0.1 is the SSH server's loopback. On Linux set GatewayPorts if external clients must connect."
                            } else {
                                "1 · Слушатель на сервере — 127.0.0.1 это loopback SSH-сервера. Для внешних клиентов может потребоваться GatewayPorts."
                            }).size(design::SMALL).color(ink.muted));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.set_width(180.);
                                    reference::field(ui, if en { "Remote bind address" } else { "Адрес на сервере" }, &mut rule.bind, false);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(130.);
                                    reference::caption(ui, if en { "REMOTE PORT" } else { "ПОРТ НА СЕРВЕРЕ" });
                                    ui.add(egui::DragValue::new(&mut rule.listen).range(1..=65535));
                                });
                            });
                            ui.add_space(4.);
                            ui.label(RichText::new(if en {
                                "2 · Local destination on this computer — where your application listens."
                            } else {
                                "2 · Локальная цель на этом компьютере — где слушает ваше приложение."
                            }).size(design::SMALL).color(ink.muted));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.set_width(180.);
                                    reference::field(ui, if en { "Local destination host" } else { "Локальный хост назначения" }, &mut rule.dest_host, false);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(130.);
                                    reference::caption(ui, if en { "LOCAL TARGET PORT" } else { "ЛОКАЛЬНЫЙ ПОРТ ЦЕЛИ" });
                                    ui.add(egui::DragValue::new(&mut rule.dest_port).range(1..=65535));
                                });
                            });
                        }
                        TunnelKind::Socks => {
                            ui.label(RichText::new(if en {
                                "Local SOCKS5 proxy — configure applications to use socks5h://bind:listen. DNS resolves through the SSH server."
                            } else {
                                "Локальный SOCKS5-прокси — укажите в приложениях socks5h://адрес:порт. DNS разрешается через SSH-сервер."
                            }).size(design::SMALL).color(ink.muted));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                ui.vertical(|ui| {
                                    ui.set_width(180.);
                                    reference::field(ui, if en { "Proxy bind address" } else { "Адрес прокси" }, &mut rule.bind, false);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(130.);
                                    reference::caption(ui, if en { "SOCKS5 PORT" } else { "ПОРТ SOCKS5" });
                                    ui.add(egui::DragValue::new(&mut rule.listen).range(1..=65535));
                                });
                            });
                        }
                    }
                    if !rule.loopback_bind() {
                        ui.add_space(4.);
                        ui.label(
                            RichText::new(if en {
                                "Warning: a non-loopback bind exposes this listener to other devices on the network. Prefer 127.0.0.1 unless you really need LAN access."
                            } else {
                                "Внимание: адрес вне loopback открывает слушатель другим устройствам сети. Предпочитайте 127.0.0.1, если доступ по сети не нужен."
                            })
                            .size(design::SMALL)
                            .color(ink.warn),
                        );
                    }
                    ui.add_space(4.);
                    if !t.guided {
                        ui.collapsing(if en { "Options" } else { "Параметры" }, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(160.);
                                    reference::field(ui, if en { "Group" } else { "Группа" }, &mut rule.group, false);
                                });
                                ui.checkbox(&mut rule.favorite, if en { "Favorite" } else { "Избранное" });
                                ui.checkbox(&mut rule.auto_reconnect, if en { "Auto reconnect" } else { "Автопереподключение" });
                                ui.checkbox(&mut rule.on_startup, if en { "Start with application" } else { "Запускать с приложением" });
                            });
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(170.);
                                reference::caption(ui, if en { "GROUP (OPTIONAL)" } else { "ГРУППА (НЕОБЯЗАТЕЛЬНО)" });
                                ui.add(
                                    egui::TextEdit::singleline(&mut rule.group)
                                        .desired_width(170.)
                                        .background_color(ink.field),
                                );
                            });
                            ui.checkbox(&mut rule.auto_reconnect, if en { "Auto reconnect" } else { "Автопереподключение" });
                            ui.checkbox(&mut rule.on_startup, if en { "Start with app" } else { "Запускать с приложением" });
                        });
                    }
                    ui.add_space(6.);
                    // Live validation + generated OpenSSH command.
                    let host_opt = hosts.iter().find(|h| h.id == rule.host_id);
                    let validation = match host_opt {
                        Some(h) => rule.validate(h),
                        None => Err(anyhow::anyhow!(if en { "Select a saved SSH gateway host." } else { "Выберите сохранённый SSH-шлюз." })),
                    };
                    if let Err(e) = &validation {
                        ui.label(RichText::new(format!("{} · {e}", if en { "Needs attention" } else { "Проверьте настройки" })).size(design::SMALL).color(ink.warn));
                    }
                    let command = host_opt.map(|h| rule.preview_command(h)).unwrap_or_else(|| "ssh -N …".into());
                    Frame::NONE
                        .fill(ink.field)
                        .stroke(Stroke::new(1., ink.border))
                        .corner_radius(design::RADIUS_CONTROL)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&command).font(design::mono(11.5)).color(ink.accent),
                                    )
                                    .truncate()
                                    .selectable(true),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button(if en { "Copy" } else { "Копировать" }).clicked() {
                                        copy_command = Some(command.clone());
                                    }
                                });
                            });
                        });
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8., 6.);
                        if ui.button(if en { "Check port availability" } else { "Проверить доступность порта" }).clicked() {
                            let (msg, ok) = match rule.check_port_available() {
                                Ok(()) => (
                                    if !rule.loopback_bind() {
                                        if en { "Address is bindable, but it is exposed beyond localhost.".into() } else { "Адрес доступен для привязки, но открыт вне localhost.".into() }
                                    } else if en { "Port is available on this computer.".into() } else { "Порт свободен на этом компьютере.".into() },
                                    true,
                                ),
                                Err(e) => (format!("{e:#}"), false),
                            };
                            port_check_out = Some((msg, ok));
                        }
                        if ui.button(if en { "Test running tunnel" } else { "Проверить туннель" }).clicked() {
                            let running = t.running.get(&rule.id).is_some_and(|r| r.wanted && r.last_error.is_none());
                            let (msg, ok) = if !running {
                                (if en { "Start the tunnel first — run the test after it is active.".into() } else { "Сначала запустите туннель, затем проверьте соединение.".into() }, false)
                            } else if rule.kind == TunnelKind::Socks {
                                match std::net::TcpStream::connect_timeout(
                                    &format!("{}:{}", rule.bind, rule.listen).parse().unwrap_or_else(|_| "127.0.0.1:1080".parse().unwrap()),
                                    Duration::from_secs(2),
                                ) {
                                    Ok(_) => (if en { "SOCKS listener accepts connections. Configure apps with socks5h://bind:port.".into() } else { "SOCKS-слушатель принимает подключения. Укажите socks5h://адрес:порт.".into() }, true),
                                    Err(e) => (format!("{}: {e}", if en { "Connection test failed" } else { "Проверка не удалась" }), false),
                                }
                            } else {
                                match std::net::TcpStream::connect_timeout(
                                    &format!("{}:{}", rule.bind, rule.listen).parse().unwrap_or_else(|_| "127.0.0.1:18080".parse().unwrap()),
                                    Duration::from_secs(2),
                                ) {
                                    Ok(_) => (if en { "Tunnel listener accepts connections." } else { "Слушатель туннеля принимает подключения." }.into(), true),
                                    Err(e) => (format!("{}: {e}", if en { "Connection test failed" } else { "Проверка не удалась" }), false),
                                }
                            };
                            test_result = Some((msg, ok));
                        }
                        if let Some((msg, ok)) = &t.port_check {
                            ui.label(RichText::new(msg).size(design::SMALL).color(if *ok { ink.live } else { ink.warn }));
                        }
                        if let Some((msg, ok)) = &test_result {
                            ui.label(RichText::new(msg).size(design::SMALL).color(if *ok { ink.live } else { ink.warn }));
                        }
                    });
                    if t.guided {
                        ui.add_space(4.);
                        ui.label(
                            RichText::new(match rule.kind {
                                TunnelKind::Local => if en {
                                    "Troubleshooting: if the local port is busy, pick another local port. If the connection closes immediately, verify that the server-side destination listens on the server (127.0.0.1 there, not your PC)."
                                } else {
                                    "Диагностика: если локальный порт занят, выберите другой. Если соединение сразу закрывается, убедитесь, что приложение слушает на стороне сервера (127.0.0.1 там, а не на вашем ПК)."
                                },
                                TunnelKind::Remote => if en {
                                    "Troubleshooting: check AllowTcpForwarding and GatewayPorts on the SSH server. If clients fail to connect, try binding 127.0.0.1 and using the server itself as the client."
                                } else {
                                    "Диагностика: проверьте AllowTcpForwarding и GatewayPorts на SSH-сервере. Если клиенты не подключаются, попробуйте 127.0.0.1 и проверьте с самого сервера."
                                },
                                TunnelKind::Socks => if en {
                                    "Troubleshooting: applications must explicitly use the SOCKS5 proxy; it is not a transparent system-wide VPN. Prefer socks5h:// so DNS is resolved remotely."
                                } else {
                                    "Диагностика: приложения должны явно использовать SOCKS5-прокси; это не системный VPN. Используйте socks5h://, чтобы DNS разрешался удалённо."
                                },
                            })
                            .size(design::SMALL)
                            .color(ink.subtle),
                        );
                    }
                });
                if let Some(cmd) = copy_command {
                    ui.ctx().copy_text(cmd);
                }
                if let Some(ok) = port_check_out {
                    t.port_check = Some(ok);
                }
                if let Some(res) = test_result {
                    t.port_check = Some(res);
                }
            } else {
                reference::panel(ui, true).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(220.);
                    design::empty(
                        ui,
                        if self.extras.prefs.appearance.english {
                            "No rule selected"
                        } else {
                            "Правило не выбрано"
                        },
                        if self.extras.prefs.appearance.english {
                            "Select a rule on the left, open Guided mode for a plain-language assistant, or create a new tunnel."
                        } else {
                            "Выберите правило слева, откройте режим «Мастер» для пошаговой подсказки или создайте новый туннель."
                        },
                    );
                    if ui
                        .add(reference::primary_ui(
                            ui,
                            if self.extras.prefs.appearance.english {
                                "Start guided setup"
                            } else {
                                "Начать настройку с мастером"
                            },
                        ))
                        .clicked()
                    {
                        let host = hosts.first().map(|h| h.id).unwrap_or(0);
                        t.draft = TunnelRule::new(host, t.list.len() + 1);
                        t.draft.listen = 18080;
                        t.draft.dest_port = 8080;
                        t.editing = true;
                        t.guided = true;
                        t.port_check = None;
                    }
                });
            }
        });
        if let Some(id) = t.confirm_expose {
            let summary = t
                .list
                .iter()
                .find(|r| r.id == id)
                .map(|r| format!("{} — {}", r.name, r.summary()))
                .unwrap_or_default();
            if let Some(yes) = confirm(
                ui.ctx(),
                ("tunnel-expose", id),
                "Expose tunnel listener?",
                &format!("{summary}\nThis address is not loopback and may be reachable from other devices on the network. Continue?"),
                "Expose and start",
            ) {
                t.confirm_expose = None;
                if yes {
                    let started = t
                        .list
                        .iter()
                        .find(|r| r.id == id)
                        .cloned()
                        .map(|rule| tunnels::start(&rule).map(|task_id| (rule.id, task_id)));
                    if let Some(Ok((rid, task_id))) = started {
                        t.running.insert(
                            rid,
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
        }
        if let Some(id) = remove {
            if let Some(rt) = t.running.get(&id) {
                if rt.wanted {
                    tunnels::stop(rt.task_id)?;
                }
            }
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
                3 => {
                    if let Some(rt) = t.running.get_mut(&id) {
                        tunnels::stop(rt.task_id)?;
                        rt.retry_at = Some(Instant::now() + Duration::from_secs(1));
                        rt.last_error = Some("Restart requested".into());
                    }
                }
                0 => {
                    if let Some(rule) = rule {
                        if !rule.auto_reconnect && rule.listen == 0 {
                            t.error = "Invalid tunnel".into();
                        } else {
                            let dashboard = crate::ipc::dashboard().ok();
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
                        copy.on_startup = false;
                        copy.id = tunnels::new_id(&t.list);
                        t.list.push(copy);
                        tunnels::save(&t.list)?;
                    }
                }
                _ => {}
            }
        }
        let groups: Vec<String> = t
            .list
            .iter()
            .map(|r| r.group.clone())
            .filter(|g| !g.is_empty())
            .collect();
        if !groups.is_empty() {
            ui.add_space(8.);
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if self.extras.prefs.appearance.english {
                            "Groups"
                        } else {
                            "Группы"
                        })
                        .size(design::META)
                        .color(ink.muted),
                    );
                    let mut names = groups.clone();
                    names.sort();
                    names.dedup();
                    for g in names {
                        let mut started = 0;
                        let total = t.list.iter().filter(|r| r.group == g).count();
                        for rule in t.list.iter().filter(|r| r.group == g) {
                            if t.running.get(&rule.id).is_some_and(|r| r.wanted) {
                                started += 1;
                            }
                        }
                        design::badge(ui, &format!("{g} · {started}/{total}"), started > 0);
                        if ui
                            .add(egui::Button::new(
                                RichText::new(format!("▶ {g}")).size(design::SMALL),
                            ))
                            .clicked()
                        {
                            for rule in t.list.iter().filter(|r| r.group == g) {
                                if t.running.get(&rule.id).is_some_and(|r| r.wanted) {
                                    continue;
                                }
                                if let Ok(task_id) =
                                    tunnels::start(rule).map_err(|e| t.error = format!("{e:#}"))
                                {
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
                        if ui
                            .add(egui::Button::new(
                                RichText::new(format!("■ {g}")).size(design::SMALL),
                            ))
                            .clicked()
                        {
                            for rule in t.list.iter().filter(|r| r.group == g) {
                                if let Some(rt) = t.running.get_mut(&rule.id) {
                                    rt.wanted = false;
                                    rt.retry_at = None;
                                    let tid = rt.task_id;
                                    let _ = tunnels::stop(tid);
                                }
                            }
                        }
                    }
                });
            });
        }
        if !t.message.is_empty() {
            ui.colored_label(ink.live, &t.message);
        }
        if !t.error.is_empty() {
            ui.colored_label(ink.danger, &t.error);
        }
        Ok(())
    }
    pub(super) fn logs_ui(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<()> {
        let ink = design::Ink::of(ui);
        let rc = design::route(Logs).color_ui(ui);
        let en = self.extras.prefs.appearance.english;
        let mut tab = self.extras.logs.tab;
        if reference::tabs(
            ui,
            &mut tab,
            &[
                (
                    0,
                    if en {
                        "System logs"
                    } else {
                        "Системные журналы"
                    },
                ),
                (
                    1,
                    if en {
                        "User activity"
                    } else {
                        "Активность"
                    },
                ),
                (
                    2,
                    if en {
                        "Diagnostic report"
                    } else {
                        "Диагностика"
                    },
                ),
            ],
        ) {
            self.extras.logs.tab = tab;
        }
        ui.add_space(10.);
        let tab = self.extras.logs.tab;
        match tab {
            0 => {
                let mut refresh = false;
                let mut copy = false;
                let mut export = false;
                let mut open_folder = false;
                let mut clear = false;
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        ui.add(
                            egui::TextEdit::singleline(&mut self.extras.logs.search)
                                .hint_text(if en { "Search logs" } else { "Поиск по журналам" })
                                .desired_width(200.)
                                .background_color(ink.field)
                                .margin(egui::Margin::symmetric(9, 6)),
                        );
                        egui::ComboBox::from_id_salt("log-sev")
                            .selected_text(if self.extras.logs.severity.is_empty() {
                                if en { "All severities" } else { "Все уровни" }.into()
                            } else {
                                self.extras.logs.severity.clone()
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.extras.logs.severity,
                                    String::new(),
                                    if en { "All severities" } else { "Все уровни" },
                                );
                                for s in ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"] {
                                    ui.selectable_value(&mut self.extras.logs.severity, s.into(), s);
                                }
                            });
                        ui.add(
                            egui::TextEdit::singleline(&mut self.extras.logs.component)
                                .hint_text("Component")
                                .desired_width(120.)
                                .background_color(ink.field)
                                .margin(egui::Margin::symmetric(9, 6)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            clear = ui
                                .add(egui::Button::new(
                                    RichText::new(if en {
                                        "Clear system logs…"
                                    } else {
                                        "Очистить журналы…"
                                    })
                                    .size(design::SMALL)
                                    .color(ink.danger),
                                ))
                                .clicked();
                            open_folder = ui
                                .add(egui::Button::new(
                                    RichText::new(if en { "Open folder" } else { "Открыть папку" })
                                        .size(design::SMALL),
                                ))
                                .clicked();
                            if self.extras.logs.selected.is_some() {
                                export = ui
                                    .add(egui::Button::new(
                                        RichText::new(if en { "Export entry" } else { "Экспорт" })
                                            .size(design::SMALL),
                                    ))
                                    .clicked();
                                copy = ui
                                    .add(egui::Button::new(
                                        RichText::new(if en { "Copy entry" } else { "Копировать" })
                                            .size(design::SMALL),
                                    ))
                                    .clicked();
                            }
                            refresh = ui
                                .add(egui::Button::new(
                                    RichText::new(if en { "Refresh" } else { "Обновить" })
                                        .size(design::SMALL),
                                ))
                                .clicked();
                        });
                    });
                    if !self.extras.logs.message.is_empty() {
                        ui.label(
                            RichText::new(&self.extras.logs.message)
                                .size(design::SMALL)
                                .color(ink.live),
                        );
                    }
                    if self.extras.logs.clear_confirm {
                        ui.add_space(4.);
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                ink.danger,
                                if en {
                                    "Clear local system logs? Diagnostic logs will be recreated on next events."
                                } else {
                                    "Очистить локальные системные журналы? Диагностические журналы будут созданы заново."
                                },
                            );
                            if ui
                                .add(design::danger_button(ui, if en { "Clear" } else { "Очистить" }))
                                .clicked()
                            {
                                self.extras.logs.message = match crate::logging::clear_logs() {
                                    Ok(_) => "Cleared".into(),
                                    Err(e) => e.to_string(),
                                };
                                self.extras.logs.refreshed = None;
                                self.extras.logs.selected = None;
                                self.extras.logs.clear_confirm = false;
                            }
                            if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                                self.extras.logs.clear_confirm = false;
                            }
                        });
                    }
                });
                if refresh {
                    self.extras.logs.refreshed = None;
                }
                if clear {
                    self.extras.logs.clear_confirm = true;
                }
                if open_folder {
                    open_log_folder();
                }
                if let Some(text) = self.extras.logs.selected.clone() {
                    if copy {
                        ui.ctx().copy_text(text.clone());
                    }
                    if export {
                        if let Ok(dir) = xterm_core::platform::log_root() {
                            let path = dir.join(format!(
                                "selection-{}.txt",
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis()
                            ));
                            self.extras.logs.message = match session::atomic(&path, text.as_bytes())
                            {
                                Ok(_) => path.display().to_string(),
                                Err(e) => e.to_string(),
                            };
                        }
                    }
                }
                ui.add_space(8.);
                let cutoff = if self.extras.logs.hours == 0 {
                    0
                } else {
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs()
                        .saturating_sub(self.extras.logs.hours as u64 * 3600)
                };
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        reference::section(
                            ui,
                            if en {
                                "System log"
                            } else {
                                "Системный журнал"
                            },
                        );
                        ui.label(
                            RichText::new(format!("{}", self.extras.logs.records.len()))
                                .font(design::mono(11.))
                                .color(ink.subtle),
                        );
                        let mut hours = self.extras.logs.hours;
                        let options = [
                            (0, if en { "Any time" } else { "Всё время" }),
                            (1, if en { "Last hour" } else { "Час" }),
                            (24, if en { "Today" } else { "Сегодня" }),
                            (168, if en { "Last week" } else { "Неделя" }),
                        ];
                        if reference::tabs(ui, &mut hours, &options) {
                            self.extras.logs.hours = hours;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if self.extras.logs.paused {
                                if en {
                                    "Resume live updates"
                                } else {
                                    "Возобновить обновление"
                                }
                            } else if en {
                                "Pause live updates"
                            } else {
                                "Пауза обновления"
                            };
                            if ui
                                .add(egui::Button::new(RichText::new(label).size(design::SMALL)))
                                .clicked()
                            {
                                self.extras.logs.paused = !self.extras.logs.paused;
                            }
                            if self.extras.logs.paused {
                                ui.label(
                                    RichText::new(if en { "PAUSED" } else { "ПАУЗА" })
                                        .font(design::mono(9.5))
                                        .color(ink.warn),
                                );
                            }
                        });
                    });
                    ui.add_space(4.);
                    if !self.extras.logs.paused
                        && self
                            .extras
                            .logs
                            .refreshed
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                    {
                        self.extras.logs.records = crate::logging::read_system(500);
                        self.extras.logs.refreshed = Some(Instant::now());
                    }
                    let count_sev = |sev: &str| {
                        self.extras
                            .logs
                            .records
                            .iter()
                            .filter(|r| r.severity == sev)
                            .count()
                    };
                    let errors = count_sev("ERROR");
                    let warns = count_sev("WARN");
                    let infos = count_sev("INFO");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                        let mut current = self.extras.logs.severity.clone();
                        let mut changed = false;
                        for (value, label, color) in [
                            (
                                String::new(),
                                format!(
                                    "{} {}",
                                    if en { "All" } else { "Все" },
                                    self.extras.logs.records.len()
                                ),
                                ink.muted,
                            ),
                            (
                                "WARN".to_string(),
                                format!(
                                    "{} {}",
                                    if en {
                                        "Warnings"
                                    } else {
                                        "Предупреждения"
                                    },
                                    warns
                                ),
                                ink.warn,
                            ),
                            (
                                "ERROR".to_string(),
                                format!("{} {}", if en { "Errors" } else { "Ошибки" }, errors),
                                ink.danger,
                            ),
                            (
                                "INFO".to_string(),
                                format!("{} {}", if en { "Info" } else { "Инфо" }, infos),
                                ink.subtle,
                            ),
                        ] {
                            let active = current == value;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(label).size(design::SMALL).color(if active {
                                            ink.text
                                        } else {
                                            color
                                        }),
                                    )
                                    .fill(if active { ink.selected } else { ink.control })
                                    .stroke(Stroke::new(
                                        1.,
                                        if active { color } else { ink.border },
                                    )),
                                )
                                .clicked()
                                && !active
                            {
                                current = value;
                                changed = true;
                            }
                        }
                        if changed {
                            self.extras.logs.severity = current;
                        }
                        if ui
                            .add(egui::Button::new(
                                RichText::new(if en {
                                    "Export filtered…"
                                } else {
                                    "Экспорт отфильтрованного…"
                                })
                                .size(design::SMALL),
                            ))
                            .clicked()
                        {
                            if let Ok(dir) = xterm_core::platform::log_root() {
                                let path = dir.join(format!(
                                    "filtered-{}.txt",
                                    std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_millis()
                                ));
                                let text = self
                                    .extras
                                    .logs
                                    .records
                                    .iter()
                                    .map(|r| {
                                        format!(
                                            "{} [{:<5}] {:<12} {}: {}",
                                            epoch_clock(r.time),
                                            r.severity,
                                            r.component,
                                            r.event,
                                            r.detail
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                self.extras.logs.message =
                                    match session::atomic(&path, text.as_bytes()) {
                                        Ok(_) => format!("Saved {}", path.display()),
                                        Err(e) => e.to_string(),
                                    };
                            }
                        }
                    });
                    let q = self.extras.logs.search.to_lowercase();
                    let sev = self.extras.logs.severity.clone();
                    let comp = self.extras.logs.component.to_lowercase();
                    let rows: Vec<_> = self
                        .extras
                        .logs
                        .records
                        .iter()
                        .rev()
                        .filter(|r| r.time >= cutoff)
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
                        .cloned()
                        .collect();
                    if !self.extras.logs.paused {
                        ui.ctx().request_repaint_after(Duration::from_secs(2));
                    }
                    if rows.is_empty() {
                        design::empty(
                            ui,
                            if en {
                                "No matching entries"
                            } else {
                                "Нет совпадений"
                            },
                            if en {
                                "Try a different component, severity or time range."
                            } else {
                                "Попробуйте другой компонент, уровень или диапазон времени."
                            },
                        );
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("system-log")
                        .max_height(330.)
                        .show_rows(ui, 27., rows.len(), |ui, range| {
                            for r in &rows[range] {
                                let color = match r.severity.as_str() {
                                    "ERROR" => ink.danger,
                                    "WARN" => ink.warn,
                                    _ => ink.muted,
                                };
                                let text = format!(
                                    "{} [{:<5}] {:<12} {}: {}",
                                    epoch_clock(r.time),
                                    r.severity,
                                    r.component,
                                    r.event,
                                    r.detail
                                );
                                let selected = self.extras.logs.selected.as_ref() == Some(&text);
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 27.),
                                    Sense::click(),
                                );
                                let fill = if selected {
                                    ink.selected
                                } else if response.hovered() {
                                    ink.hover
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(rect, 4., fill);
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(
                                        rect.min + egui::vec2(0., 5.),
                                        egui::vec2(2., 17.),
                                    ),
                                    1.,
                                    color,
                                );
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    text.clone(),
                                    design::mono(11.),
                                    if selected { ink.text } else { ink.muted },
                                );
                                job.wrap =
                                    egui::text::TextWrapping::truncate_at_width(rect.width() - 16.);
                                let galley = ui.painter().fonts_mut(|f| f.layout_job(job));
                                ui.painter().galley(
                                    rect.min
                                        + egui::vec2(10., (rect.height() - galley.size().y) * 0.5),
                                    galley,
                                    ink.muted,
                                );
                                if response.clicked() {
                                    self.extras.logs.selected = (!selected).then_some(text);
                                }
                                response.on_hover_text(&r.source);
                            }
                        });
                    if let Some(detail) = self.extras.logs.selected.clone() {
                        ui.add_space(6.);
                        Frame::NONE
                            .fill(ink.field)
                            .stroke(Stroke::new(1., ink.border))
                            .corner_radius(design::RADIUS_CONTROL)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                design::kicker_text(
                                    ui,
                                    if en {
                                        "EVENT DETAILS"
                                    } else {
                                        "ДЕТАЛИ СОБЫТИЯ"
                                    },
                                    rc,
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&detail)
                                            .font(design::mono(11.5))
                                            .color(ink.text),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    }
                });
            }
            1 => {
                let mut settings = self.extras.prefs.activity.clone();
                let mut save = false;
                let mut clear_activity = false;
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(ui, if en { "Activity history" } else { "История активности" });
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(if en {
                            "Optional local record of launches, navigation and configuration changes. Off by default; system logs stay independent."
                        } else {
                            "Необязательная локальная запись запусков, навигации и изменений настроек. По умолчанию выключена; системные журналы независимы."
                        })
                        .size(design::SMALL)
                        .color(ink.muted),
                    );
                    ui.add_space(4.);
                    if ui
                        .checkbox(
                            &mut settings.enabled,
                            if en {
                                "Enable local activity history"
                            } else {
                                "Включить локальную историю активности"
                            },
                        )
                        .changed()
                    {
                        save = true;
                    }
                    ui.horizontal(|ui| {
                        ui.label(if en { "Keep for" } else { "Хранить" });
                        if ui
                            .add(
                                egui::DragValue::new(&mut settings.retention_days)
                                    .range(1..=365)
                                    .suffix(if en { " days" } else { " дн." }),
                            )
                            .changed()
                        {
                            save = true;
                        }
                    });
                    ui.separator();
                    ui.label(
                        RichText::new(if en { "Record categories" } else { "Категории записи" })
                            .size(design::META)
                            .color(ink.muted),
                    );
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
                        save = true;
                    }
                    let rows = crate::logging::activity_rows();
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} {} · {}",
                                rows.len(),
                                if en { "records" } else { "записей" },
                                crate::logging::activity_file()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default()
                            ))
                            .font(design::mono(10.5))
                            .color(ink.subtle),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.extras.logs.export_path)
                                .hint_text(if en { "Export path" } else { "Путь экспорта" })
                                .desired_width(190.)
                                .background_color(ink.field)
                                .margin(egui::Margin::symmetric(9, 6)),
                        );
                        if ui.button(if en { "Export" } else { "Экспорт" }).clicked()
                            && !self.extras.logs.export_path.trim().is_empty()
                        {
                            match crate::logging::export_activity(std::path::Path::new(
                                self.extras.logs.export_path.trim(),
                            )) {
                                Ok(n) => {
                                    self.extras.logs.message =
                                        format!("Exported {n} activity records")
                                }
                                Err(e) => {
                                    self.extras.logs.message = format!("Export failed: {e:#}")
                                }
                            }
                        }
                        clear_activity = ui
                            .add(egui::Button::new(
                                RichText::new(if en {
                                    "Clear all activity…"
                                } else {
                                    "Очистить активность…"
                                })
                                .size(design::SMALL)
                                .color(ink.danger),
                            ))
                            .clicked();
                    });
                    if self.extras.logs.clear_confirm {
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                ink.danger,
                                if en {
                                    "Delete all optional activity history?"
                                } else {
                                    "Удалить всю необязательную историю активности?"
                                },
                            );
                            if ui
                                .add(design::danger_button(
                                    ui,
                                    if en { "Delete all" } else { "Удалить всё" },
                                ))
                                .clicked()
                            {
                                let _ = crate::logging::clear_activity();
                                self.extras.logs.clear_confirm = false;
                            }
                            if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                                self.extras.logs.clear_confirm = false;
                            }
                        });
                    }
                });
                if save {
                    let mut p = self.extras.prefs.clone();
                    p.activity = settings;
                    let _ = self.save_prefs(p);
                }
                if clear_activity {
                    self.extras.logs.clear_confirm = true;
                }
                let rows = crate::logging::activity_rows();
                ui.add_space(8.);
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        reference::section(ui, if en { "Records" } else { "Записи" });
                        ui.label(
                            RichText::new(format!("{}", rows.len()))
                                .font(design::mono(11.))
                                .color(ink.subtle),
                        );
                    });
                    ui.add_space(4.);
                    if rows.is_empty() {
                        ui.label(
                            RichText::new(if en {
                                "No activity recorded. Enable activity history above to keep optional local records."
                            } else {
                                "Активность не записана. Включите историю выше, чтобы сохранять необязательные локальные записи."
                            })
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("activity-log")
                        .max_height(300.)
                        .show(ui, |ui| {
                            for (i, v) in rows.iter().rev().enumerate() {
                                let text = format!(
                                    "{} {} {} — {}",
                                    v.get("time").and_then(|x| x.as_u64()).unwrap_or(0),
                                    v.get("category").and_then(|x| x.as_str()).unwrap_or(""),
                                    v.get("action").and_then(|x| x.as_str()).unwrap_or(""),
                                    v.get("detail").and_then(|x| x.as_str()).unwrap_or("")
                                );
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&text)
                                                .font(design::mono(10.5))
                                                .color(ink.muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&text);
                                    if ui
                                        .add(egui::Button::new(
                                            RichText::new(if en { "Delete" } else { "Удалить" })
                                                .size(design::SMALL)
                                                .color(ink.danger),
                                        ))
                                        .clicked()
                                    {
                                        delete_activity_line(rows.len() - 1 - i);
                                    }
                                });
                            }
                        });
                });
            }
            _ => {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(ui, if en { "Diagnostic report" } else { "Диагностический отчёт" });
                    ui.add_space(6.);
                    ui.label(if en {
                        "Generate a sanitized local diagnostic report for troubleshooting. Includes version, OS/CPU, settings summary, daemon status and redacted recent logs; never includes passwords, vault contents, tokens or terminal output."
                    } else {
                        "Создайте локальный санитизированный отчёт для диагностики: версия, ОС/CPU, сводка настроек, состояние демона и очищенные недавние журналы. Пароли, содержимое хранилища, токены и вывод терминала не включаются."
                    });
                    ui.add_space(6.);
                    let mut generate = false;
                    let mut copy_report = false;
                    ui.horizontal(|ui| {
                        generate = ui
                            .add(reference::primary_ui(
                                ui,
                                if en {
                                    "Generate diagnostic report"
                                } else {
                                    "Создать диагностический отчёт"
                                },
                            ))
                            .clicked();
                        if !self.extras.logs.report.is_empty() {
                            copy_report = ui
                                .button(if en { "Copy report" } else { "Копировать отчёт" })
                                .clicked();
                        }
                    });
                    if !self.extras.logs.message.is_empty() {
                        ui.label(
                            RichText::new(&self.extras.logs.message)
                                .size(design::SMALL)
                                .color(ink.live),
                        );
                    }
                    if generate {
                        match crate::logging::diagnostic_report() {
                            Ok((path, report)) => {
                                self.extras.logs.report = report;
                                self.extras.logs.message = format!("Saved {}", path.display());
                            }
                            Err(e) => {
                                self.extras.logs.message = format!("Report failed: {e:#}")
                            }
                        }
                    }
                    if copy_report {
                        ui.ctx().copy_text(self.extras.logs.report.clone());
                    }
                    if !self.extras.logs.report.is_empty() {
                        ui.add_space(6.);
                        Frame::NONE
                            .fill(ink.field)
                            .stroke(Stroke::new(1., ink.border))
                            .corner_radius(design::RADIUS)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .id_salt("report")
                                    .max_height(320.)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&self.extras.logs.report)
                                                    .font(design::mono(11.))
                                                    .color(ink.text),
                                            )
                                            .selectable(true)
                                            .wrap(),
                                        );
                                    });
                            });
                    }
                });
            }
        }
        let _ = d;
        Ok(())
    }
}
impl KeysUi {
    fn start(&mut self, operation: impl FnOnce() -> Result<String> + Send + 'static) {
        if self.worker.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(operation());
        });
    }
    fn editing_id(&self) -> Option<u64> {
        self.selected
    }
    fn selected_record(&self) -> Option<&KeyRecord> {
        self.editing_id()
            .and_then(|id| self.list.iter().find(|k| k.id == id))
    }
}
fn epoch_clock(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, m, s) = (rem / 3600, rem / 60 % 60, rem % 60);
    // civil-from-days (Howard Hinnant), valid for the Unix epoch range.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02} {h:02}:{m:02}:{s:02}")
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

impl TunnelsUi {
    pub(super) fn running_count(&self) -> usize {
        self.running.values().filter(|r| r.wanted).count()
    }
    pub(super) fn refresh(&mut self, ctx: &egui::Context) -> Result<()> {
        let t = self;
        let interval = Duration::from_secs(2);
        if t.loaded && !t.running.values().any(|r| r.wanted) {
            return Ok(());
        }
        if let Some(last) = t.checked {
            if last.elapsed() < interval {
                ctx.request_repaint_after(interval - last.elapsed().min(interval));
                return Ok(());
            }
        }
        t.checked = Some(Instant::now());
        ctx.request_repaint_after(interval);
        if !t.loaded {
            t.list = tunnels::load()?;
            t.draft = t
                .list
                .first()
                .cloned()
                .unwrap_or_else(|| TunnelRule::new(0, 1));
            if t.list.is_empty() {
                t.loaded = true;
                return Ok(());
            }
        }
        let dashboard = crate::ipc::dashboard()?;
        if !t.loaded {
            t.loaded = true;
            for rule in &t.list {
                let existing = dashboard.tasks.iter().find(|job| {
                    job.spec.command.is_empty()
                        && job.spec.name == rule.task_name()
                        && job.process.exit.is_none()
                });
                let (task_id, elapsed) = if let Some(job) = existing {
                    (job.process.id, job.elapsed)
                } else if rule.on_startup {
                    match tunnels::start(rule) {
                        Ok(id) => (id, 0),
                        Err(e) => {
                            t.error = format!("{} · {e:#}", rule.name);
                            continue;
                        }
                    }
                } else {
                    continue;
                };
                t.running.insert(
                    rule.id,
                    RunningTunnel {
                        task_id,
                        started: Instant::now()
                            .checked_sub(Duration::from_secs(elapsed))
                            .unwrap_or_else(Instant::now),
                        retry_at: None,
                        attempts: 0,
                        last_error: None,
                        wanted: true,
                    },
                );
            }
            return Ok(());
        }
        // Reconcile running daemon tasks and auto-reconnect.
        let tasks = Some(&dashboard.tasks);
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
                        rt.wanted = false;
                        rt.last_error = Some("Process stopped".into());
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

        Ok(())
    }
}
