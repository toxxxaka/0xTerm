use super::*;
use crate::session::{SavedPane, SavedTab, Session};
use anyhow::Context;
impl TerminalApp {
    pub(super) fn snapshot(&self) -> Result<Session> {
        self.layout(Pane::cwd)
    }
    pub(super) fn layout(
        &self,
        mut dir: impl FnMut(&Pane) -> Result<std::path::PathBuf>,
    ) -> Result<Session> {
        let mut tabs = vec![];
        for t in self
            .tabs
            .iter()
            .chain(self.extras.spaces.others.iter().flat_map(|s| &s.tabs))
        {
            let mut panes = vec![];
            for p in &t.panes {
                panes.push(SavedPane {
                    id: p.id,
                    name: p.name.clone(),
                    cwd: dir(p).with_context(|| format!("Каталог панели {}", p.name))?,
                    font: p.font_size,
                    profile: p.profile.clone(),
                });
            }
            tabs.push(SavedTab {
                name: t.name.clone(),
                active: t.active,
                tree: t.tree.clone(),
                panes,
                pinned: t.pinned,
                color: t.color,
            });
        }
        let state = Session {
            spaces: self.space_groups(),
            version: 1,
            current: self.current,
            tabs,
        };
        state.validate()?;
        Ok(state)
    }
    pub(super) fn restore(&mut self, ctx: &egui::Context, state: Session) -> Result<()> {
        state.validate()?;
        let mut tabs = vec![];
        let mut serial = self.serial;
        for t in state.tabs {
            let mut panes = vec![];
            for p in t.panes {
                serial = serial.max(p.id);
                let mut cwd = p.cwd;
                let mut warning = None;
                if !p.profile.isolated() && !cwd.is_dir() {
                    warning = Some(format!("Каталог недоступен: {}", cwd.display()));
                    cwd = std::env::current_dir()?;
                }
                let mut pane = Pane::launch(
                    ctx,
                    p.id,
                    p.profile.clone(),
                    cwd.clone(),
                    &self.prompt,
                    true,
                )
                .unwrap_or_else(|e| {
                    let error = format!("{} · нет подключения: {e:#}", p.name);
                    self.extras.notice = error.clone();
                    Pane::offline(ctx, p.id, p.profile, cwd, error)
                });
                pane.name = p.name;
                pane.io_error = warning;
                pane.font_size = p.font;
                panes.push(pane);
            }
            tabs.push(Tab::rebuild(
                t.name, t.active, t.tree, panes, t.pinned, t.color,
            ));
        }
        self.tabs = tabs;
        self.unpack_spaces(state.spaces);
        self.current = state.current;
        self.serial = serial;
        self.reveal = true;
        Ok(())
    }
}

// Volatile layout references daemon handles. Never put them into session.json.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct LiveLayout {
    #[serde(default)]
    projects: Vec<Option<(std::path::PathBuf, crate::project::Env)>>,
    state: Session,
    links: std::collections::BTreeMap<usize, Link>,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Link {
    launcher: u32,
    handle: Option<u64>,
    ssh: String,
    status: Option<String>,
}
impl LiveLayout {
    // PTY output alone cannot change the layout. Compare borrowed fields
    // before allocating, validating and encoding an entire session.
    fn matches(&self, app: &TerminalApp) -> bool {
        let spaces = &app.extras.spaces;
        if self.state.spaces.len() != spaces.others.len() + 1
            || self.projects.len() != self.state.spaces.len()
        {
            return false;
        }
        let mut tabs = self.state.tabs.iter();
        let groups = std::iter::once((&spaces.name, app.current, &app.tabs, &spaces.project))
            .chain(
                spaces
                    .others
                    .iter()
                    .map(|s| (&s.name, s.current, &s.tabs, &s.project)),
            );
        for ((name, current, live, project), (g, saved)) in
            groups.zip(self.state.spaces.iter().zip(&self.projects))
        {
            if g.name != *name || g.current != current || g.count != live.len() || project != saved
            {
                return false;
            }
            for t in live {
                let Some(old) = tabs.next() else { return false };
                if old.name != t.name
                    || old.active != t.active
                    || old.tree != t.tree
                    || old.panes.len() != t.panes.len()
                    || old.pinned != t.pinned
                    || old.color != t.color
                {
                    return false;
                }
                for (p, q) in t.panes.iter().zip(&old.panes) {
                    if p.id != q.id
                        || p.name != q.name
                        || p.font_size != q.font
                        || p.profile != q.profile
                        || p.origin != q.cwd
                    {
                        return false;
                    }
                    let Some(link) = self.links.get(&p.id) else {
                        return false;
                    };
                    if link.launcher != p.launcher
                        || link.handle != p.backend.handle
                        || link.ssh != p.ssh_info
                        || link.status != p.process_status
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
}
impl TerminalApp {
    pub(super) fn publish(&mut self) -> Result<()> {
        if self
            .extras
            .layout
            .as_ref()
            .is_some_and(|prev| prev.matches(self))
        {
            return Ok(());
        }
        let spaces = &self.extras.spaces;
        let projects = std::iter::once(spaces.project.clone())
            .chain(spaces.others.iter().map(|s| s.project.clone()))
            .collect();
        let mut links = std::collections::BTreeMap::new();
        let state = self.layout(|p| {
            links.insert(
                p.id,
                Link {
                    launcher: p.launcher,
                    handle: p.backend.handle,
                    ssh: p.ssh_info.clone(),
                    status: p.process_status.clone(),
                },
            );
            Ok(p.origin.clone())
        })?;
        let live = Box::new(LiveLayout {
            state,
            links,
            projects,
        });
        crate::ipc::request(xterm_core::Request::Layout(serde_json::to_vec(&live)?))?;
        self.extras.layout = Some(live);
        Ok(())
    }
    pub(super) fn reconnect(
        &mut self,
        ctx: &egui::Context,
        mut infos: Vec<xterm_core::Info>,
        data: &[u8],
    ) -> Result<()> {
        if let Ok(live) = serde_json::from_slice::<LiveLayout>(data) {
            live.state.validate()?;
            self.current = live.state.current;
            for t in live.state.tabs {
                let mut panes = vec![];
                for p in t.panes {
                    self.serial = self.serial.max(p.id);
                    let link = live.links.get(&p.id);
                    let info = link
                        .and_then(|l| l.handle)
                        .and_then(|id| infos.iter().position(|v| v.id == id))
                        .map(|idx| infos.swap_remove(idx));
                    let mut pane = if let Some(info) = info {
                        Pane::attach(ctx, p.id, p.profile, p.cwd, &info)?
                    } else {
                        Pane::offline(
                            ctx,
                            p.id,
                            p.profile,
                            p.cwd,
                            link.and_then(|l| l.status.clone())
                                .unwrap_or_else(|| "Нет процесса".into()),
                        )
                    };
                    if let Some(link) = link {
                        pane.launcher = link.launcher;
                        pane.ssh_info = link.ssh.clone();
                    }
                    pane.font_size = p.font;
                    pane.name = p.name;
                    panes.push(pane);
                }
                self.tabs.push(Tab::rebuild(
                    t.name, t.active, t.tree, panes, t.pinned, t.color,
                ));
            }
            self.unpack_spaces(live.state.spaces);
            let spaces = &mut self.extras.spaces;
            for (dest, project) in std::iter::once(&mut spaces.project)
                .chain(spaces.others.iter_mut().map(|s| &mut s.project))
                .zip(live.projects)
            {
                *dest = project;
            }
        }
        // A crash between Spawn and Layout must not make a PTY unreachable.
        for info in infos {
            self.serial += 1;
            let pane = Pane::attach(
                ctx,
                self.serial,
                Profile::Default,
                std::env::current_dir()?,
                &info,
            )?;
            self.tabs.push(Tab::new(pane));
        }
        self.reveal = true;
        self.extras.notice = if self.extras.prefs.appearance.english {
            "Reconnected to daemon"
        } else {
            "Подключено к демону xTerm"
        }
        .into();
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{
        fs,
        path::Path,
        time::{Duration, Instant},
    };
    fn app(ctx: &egui::Context) -> TerminalApp {
        let p = Pane::open(ctx, 1, Profile::Sh, "/".into(), "").unwrap();
        TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(p)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        }
    }
    #[test]
    fn snapshot_after_cd_restores_nested_layout() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        a.tab().pane().backend.write(b"cd /tmp\r").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while a.tab().pane().cwd().unwrap() != Path::new("/tmp") {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        a.execute(Right, &ctx).unwrap();
        a.execute(Down, &ctx).unwrap();
        a.tab().name = "Код".into();
        a.tab().pane().name = "Сборка".into();
        a.tab().pane().font_size = 21.;
        if let Tree::Split { fraction, .. } = &mut a.tab().tree {
            *fraction = 0.37;
        }
        a.execute(New, &ctx).unwrap();
        a.execute(Prev, &ctx).unwrap();
        let snapshot = a.snapshot().unwrap();
        let json = serde_json::to_vec(&snapshot).unwrap();
        let path =
            std::env::temp_dir().join(format!("xterm-snapshot-test-{}.json", std::process::id()));
        session::atomic(&path, &json).unwrap();
        drop(a);
        let mut b = app(&ctx);
        b.restore(
            &ctx,
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap(),
        )
        .unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(b.tabs.len(), 2);
        assert_eq!(b.tab().active, 2);
        assert_eq!(b.tab().pane().cwd().unwrap(), Path::new("/tmp"));
        assert_eq!(b.tab().pane().name, "Сборка");
        assert_eq!(serde_json::to_vec(&b.snapshot().unwrap()).unwrap(), json);
        let mut bad = snapshot;
        bad.tabs[0].tree = Tree::Leaf(42);
        assert!(b.restore(&ctx, bad).is_err());
        assert_eq!(b.tabs.len(), 2);
    }
    #[test]
    fn broadcast_only_selected_and_never_implicit() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        a.execute(Right, &ctx).unwrap();
        a.execute(New, &ctx).unwrap();
        a.extras.live = true;
        // No recipients selected: nothing is sent, not even implicitly.
        a.mirror(|_| panic!("no selected recipients"));
        // Selected recipient receives exactly once; the active source never
        // receives a duplicate copy even if its recipient flag is set.
        a.tabs[0].panes[1].recipient = true;
        a.tab().pane().recipient = true;
        let mut ids = vec![];
        a.mirror(|p| ids.push(p.id));
        assert_eq!(ids, vec![2]);
        a.stop_live();
        a.mirror(|_| panic!("disabled"));
    }

    #[test]
    fn detach_reuses_processes_and_explicit_close_removes_them() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        a.execute(Right, &ctx).unwrap();
        a.tab().name = "Persistent".into();
        let pid = a.tab().pane().backend.pid().unwrap();
        a.publish().unwrap();
        drop(a);
        let (infos, live) = crate::ipc::list().unwrap();
        assert_eq!(infos.len(), 2);
        let mut b = TerminalApp {
            extras: Default::default(),
            tabs: vec![],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        b.reconnect(&ctx, infos, &live).unwrap();
        assert_eq!(b.tab().name, "Persistent");
        assert_eq!(b.tab().active, 1);
        assert_eq!(b.tab().pane().backend.pid(), Some(pid));
        b.tab().pane().backend.write(b"cd /tmp\r").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while b.tab().pane().cwd().unwrap() != Path::new("/tmp") {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        b.close(false, &ctx);
        let (remaining, _) = crate::ipc::list().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_ne!(remaining[0].pid, Some(pid));
        b.close(true, &ctx);
        assert!(b.extras.manager.quitting);
        assert!(crate::ipc::list().is_err(), "empty daemon must exit");
    }

    #[test]
    fn named_spaces_survive_detach_and_cold_restore() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        a.execute(Right, &ctx).unwrap();
        let first_pid = a.tab().pane().backend.pid();
        a.create_space(&ctx, "Работа").unwrap();
        assert!(a.create_space(&ctx, "работа").is_err());
        a.execute(New, &ctx).unwrap();
        a.tab().name = "Отчёты".into();
        let second_pid = a.tab().pane().backend.pid();
        a.publish().unwrap();
        let saved = serde_json::to_vec(&a.snapshot().unwrap()).unwrap();
        drop(a);
        let (infos, data) = crate::ipc::list().unwrap();
        assert_eq!(infos.len(), 4);
        let mut b = TerminalApp {
            extras: Default::default(),
            tabs: vec![],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        b.reconnect(&ctx, infos, &data).unwrap();
        assert_eq!(b.extras.spaces.name, "Работа");
        assert_eq!(b.tab().name, "Отчёты");
        assert_eq!(b.tab().pane().backend.pid(), second_pid);
        b.switch_space(0);
        assert_eq!(b.extras.spaces.name, "Основное");
        assert_eq!(b.tab().panes.len(), 2);
        assert_eq!(b.tab().pane().backend.pid(), first_pid);
        b.close(true, &ctx);
        assert_eq!(b.extras.spaces.name, "Работа");
        b.close(true, &ctx);
        b.close(true, &ctx);
        b.restore(&ctx, serde_json::from_slice(&saved).unwrap())
            .unwrap();
        assert_eq!(b.tab().name, "Отчёты");
        assert_eq!(b.extras.spaces.others.len(), 1);
        assert_eq!(b.extras.spaces.others[0].tabs[0].panes.len(), 2);
        let mut invalid = b.snapshot().unwrap();
        invalid.spaces[0].count = usize::MAX;
        assert!(invalid.validate().is_err());
    }
}
