use super::*;
use crate::profile::{ShellLibrary, ShellSpec};

#[derive(Default)]
pub(super) struct Editor {
    draft: Option<ShellSpec>,
    deleting: Option<u64>,
    pub search: String,
    pub quick: String,
    pub launch: Option<(Profile, Action)>,
}

impl TerminalApp {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) -> Result<bool> {
        let mut library = ShellLibrary::load()?;
        let e = &mut self.extras.profiles;
        let mut container = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut e.search).hint_text("Search installed shells"));
            if ui.button("+ Custom profile").clicked() {
                e.draft = Some(Default::default());
            }
            if ui.button("Container shell…").clicked() {
                container = true;
            }
        });
        if container {
            self.execute(Isolate, ui.ctx())?;
            return Ok(true);
        }
        let mut dirty = false;
        if let Some(s) = &mut e.draft {
            let mut close = false;
            egui::Frame::group(ui.style()).show(ui,|ui|{
                egui::Grid::new("shell-spec").show(ui,|ui|{
                    for(label,value)in [("Name",&mut s.name),("Executable",&mut s.program),("Working directory",&mut s.cwd)]{
                        ui.label(label);ui.add(egui::TextEdit::singleline(value).desired_width(325.));ui.end_row();
                    }
                    for(label,value)in [("Arguments · one per line",&mut s.args),("Environment · NAME=value",&mut s.environment)]{
                        ui.label(label);ui.add(egui::TextEdit::multiline(value).desired_width(325.).desired_rows(2));ui.end_row();
                    }
                });
                ui.small("Arguments go directly to the executable. Environment values are stored in the profile file. Keep secrets out.");
                ui.horizontal_wrapped(|ui|{
                    ui.checkbox(&mut s.login,"Login (-l)");
                    ui.checkbox(&mut s.interactive,"Interactive (-i)");
                    ui.checkbox(&mut s.favorite,"Favorite");
                });
                ui.horizontal(|ui|{
                    if ui.button("Save profile").clicked(){dirty=true;}
                    if ui.button("Cancel").clicked(){close=true;}
                });
            });
            if dirty {
                s.command()?;
                if s.id == 0 {
                    s.id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos() as u64;
                }
                library.custom.retain(|p| p.id != s.id);
                library.custom.push(s.clone());
                close = true;
            }
            if close {
                e.draft = None;
            }
        }
        let query = e.search.to_lowercase();
        let mut launch = None;
        for (profile, name) in library.entries() {
            if !name.to_lowercase().contains(&query) {
                continue;
            }
            let custom = library
                .custom
                .iter()
                .find(|p| profile == Profile::Saved(p.id))
                .cloned();
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("›_  {name}"));
                if library.default == profile {
                    ui.colored_label(chrome::MINT, "Default");
                } else if ui.button("Set default").clicked() {
                    library.default = profile.clone();
                    dirty = true;
                }
                if let Some(mut item) = custom {
                    if ui.button("Edit").clicked() {
                        e.draft = Some(item.clone());
                    }
                    if ui.button("Duplicate").clicked() {
                        item.id = 0;
                        item.name.push_str(" copy");
                        e.draft = Some(item.clone());
                    }
                    if ui.button("Delete…").clicked() {
                        e.deleting = Some(item.id);
                    }
                    if e.deleting == Some(item.id) {
                        if ui.button("Confirm delete").clicked() {
                            library.custom.retain(|p| p.id != item.id);
                            if library.default == profile {
                                library.default = Profile::Default;
                            }
                            dirty = true;
                            e.deleting = None;
                        }
                        if ui.button("Cancel").clicked() {
                            e.deleting = None;
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (a, title) in [
                    (New, "Open tab"),
                    (Right, "Split right"),
                    (Down, "Split down"),
                ] {
                    if ui.button(title).clicked() {
                        launch = Some((profile.clone(), a));
                    }
                }
            });
        }
        if dirty {
            library.save()?;
        }
        if let Some((profile, mode)) = launch {
            self.launch_shell(ui.ctx(), profile, mode)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn launch_shell(
        &mut self,
        ctx: &egui::Context,
        profile: Profile,
        mode: Action,
    ) -> Result<()> {
        if mode == New {
            self.open_profile(ctx, profile.clone())?;
        } else {
            let id = self.serial + 1;
            let cwd = self
                .tab()
                .pane()
                .cwd()
                .or_else(|_| std::env::current_dir())?;
            let pane = Pane::open(ctx, id, profile.clone(), cwd, &self.prompt)?;
            self.serial = id;
            let tab = self.tab();
            let old = tab.pane().id;
            tab.tree.split(old, id, mode == Right);
            tab.active = tab.panes.len();
            tab.panes.push(pane);
        }
        if let Ok(mut lib) = ShellLibrary::load() {
            lib.recent.retain(|x| *x != profile);
            lib.recent.insert(0, profile);
            lib.recent.truncate(6);
            lib.save()?;
        }
        Ok(())
    }
}
