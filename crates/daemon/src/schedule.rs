use super::*;
use xterm_core::security::Event;
use xterm_core::{CommandSpec, ScheduleInfo, ScheduleSpec};
pub(super) struct Entry {
    spec: ScheduleSpec,
    cmd: CommandSpec,
    due: Instant,
    paused: Option<Duration>,
    running: Option<u64>,
    error: Option<String>,
}
impl Entry {
    pub(super) fn info(&self, id: u64) -> ScheduleInfo {
        let wait = self
            .paused
            .unwrap_or_else(|| self.due.saturating_duration_since(Instant::now()));
        ScheduleInfo {
            id,
            task: self.spec.task.clone(),
            remaining: wait.as_secs() + u64::from(wait.subsec_nanos() != 0),
            interval: self.spec.interval,
            paused: self.paused.is_some(),
            running: self.running,
            desktop: self.spec.desktop,
            error: self.error.clone(),
        }
    }
    pub(super) fn pause(&mut self, paused: bool) {
        if paused {
            self.paused
                .get_or_insert_with(|| self.due.saturating_duration_since(Instant::now()));
        } else if let Some(wait) = self.paused.take() {
            self.due = Instant::now() + wait;
            self.error = None;
        }
    }
}

fn validate(spec: &TaskSpec) -> Result<()> {
    ensure!(
        !spec.name.trim().is_empty()
            && spec.name.chars().count() <= 64
            && !spec.name.chars().any(char::is_control),
        "Введите имя до 64 символов"
    );
    ensure!(
        !spec.command.trim().is_empty() && spec.command.len() <= 16384,
        "Укажите команду до 16 КиБ"
    );
    ensure!(
        spec.cwd.is_absolute() && spec.cwd.is_dir(),
        "Нужен существующий абсолютный путь"
    );
    ensure!(!spec.command.contains('\0'), "Недопустимый символ");
    Ok(())
}
impl Server {
    /// Start a daemon-owned external process (for example an SSH tunnel)
    /// without wrapping it in a shell script.
    pub(super) fn launch_external(&mut self, name: &str, cmd: CommandBuilder) -> Result<Info> {
        ensure!(
            !name.trim().is_empty() && name.len() <= 80 && !name.chars().any(char::is_control),
            "Некорректное имя туннеля"
        );
        ensure!(self.tasks.len() < 64, "Лимит 64 фоновых процессов");
        let line = cmd
            .get_argv()
            .iter()
            .map(|v| v.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        self.security
            .check(xterm_core::security::Event::Process, &line)?;
        self.serial += 1;
        let started = Instant::now();
        let process = Process::spawn(
            self.serial,
            cmd,
            TerminalSize::new(120, 32),
            name.to_string(),
        )?;
        let info = process.info();
        let spec = TaskSpec {
            name: name.to_string(),
            command: String::new(),
            cwd: std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")),
        };
        self.tasks.insert(
            info.id,
            Task {
                spec,
                desktop: false,
                scheduled: false,
                reported: true,
                process,
                started,
            },
        );
        Ok(info)
    }
    pub(super) fn launch(
        &mut self,
        spec: TaskSpec,
        mut cmd: CommandBuilder,
        desktop: bool,
        scheduled: bool,
    ) -> Result<Info> {
        validate(&spec)?;
        self.security.check(
            if scheduled {
                Event::Repeat
            } else {
                Event::Task
            },
            &spec.command,
        )?;
        if scheduled && self.tasks.len() >= 64 {
            if let Some((&id, _)) = self.tasks.iter().find(|(_, t)| t.scheduled && t.reported) {
                self.tasks.remove(&id);
            }
        }
        ensure!(
            self.tasks.len() < 64,
            "Лимит 64 задачи. Удалите завершённые запуски."
        );
        cmd.cwd(&spec.cwd);
        xterm_core::platform::append_script(&mut cmd, &spec.command);
        cmd.env("TERM", "xterm-256color");
        self.serial += 1;
        let started = Instant::now();
        let process = Process::spawn(
            self.serial,
            cmd,
            TerminalSize::new(120, 32),
            spec.name.clone(),
        )?;
        let info = process.info();
        self.tasks.insert(
            info.id,
            Task {
                spec,
                desktop,
                scheduled,
                reported: false,
                process,
                started,
            },
        );
        Ok(info)
    }
    pub(super) fn schedule(&mut self, spec: ScheduleSpec, cmd: CommandBuilder) -> Result<()> {
        validate(&spec.task)?;
        self.security.check(Event::Schedule, &spec.task.command)?;
        ensure!(self.schedules.len() < 32, "Лимит 32 расписания");
        ensure!(
            spec.delay <= 31536000 && spec.interval.is_none_or(|n| (5..=31536000).contains(&n)),
            "Интервал от 5 секунд до года"
        );
        self.serial += 1;
        self.schedules.insert(
            self.serial,
            Entry {
                due: Instant::now() + Duration::from_secs(spec.delay),
                spec,
                cmd: CommandSpec::from_builder(&cmd),
                running: None,
                paused: None,
                error: None,
            },
        );
        Ok(())
    }
    /// How long the daemon may sleep before the next useful tick. `None`
    /// means no task or schedule needs attention until a client connects.
    pub(super) fn next_wake(&self) -> Option<Duration> {
        if self.tasks.values().any(|t| !t.reported)
            || self.schedules.values().any(|e| e.running.is_some())
        {
            return Some(Duration::from_millis(25));
        }
        let now = Instant::now();
        self.schedules
            .values()
            .filter(|e| e.paused.is_none())
            .map(|e| e.due.saturating_duration_since(now))
            .min()
            .map(|wait| wait.min(Duration::from_secs(3600)))
    }
    fn notify(&mut self, msg: String, desktop: bool) {
        if self.notices.len() >= 64 {
            self.notices.pop_front();
        }
        self.notices.push_back(msg.clone());
        if desktop {
            #[cfg(target_os = "linux")]
            {
                let msg = msg
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                thread::spawn(move || {
                    let _ = std::process::Command::new("notify-send")
                        .args(["--app-name=0xTerm", "--", "0xTerm", &msg])
                        .status();
                });
            }
            #[cfg(target_os = "macos")]
            {
                thread::spawn(move || {
                    let script = format!(
                        "display notification \"{}\" with title \"0xTerm\"",
                        msg.replace('\\', "\\\\").replace('"', "\\\"")
                    );
                    let _ = std::process::Command::new("osascript")
                        .args(["-e", &script])
                        .status();
                });
            }
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            {
                let _ = msg;
            }
        }
    }
    pub(super) fn tick(&mut self) {
        let mut notices = vec![];
        for (id, t) in &mut self.tasks {
            if !t.reported {
                if let Some(exit) = t.process.info().exit {
                    t.reported = true;
                    notices.push((format!("#{} {} · {}", id, t.spec.name, exit), t.desktop));
                }
            }
        }
        for (msg, desktop) in notices {
            self.notify(msg, desktop);
        }
        let now = Instant::now();
        for (id, mut e) in std::mem::take(&mut self.schedules) {
            if let Some(job) = e.running {
                if self.tasks.get(&job).is_none_or(|t| t.reported) {
                    e.running = None;
                    let wait = Duration::from_secs(e.spec.interval.unwrap());
                    e.due = now + wait;
                    if e.paused.is_some() {
                        e.paused = Some(wait);
                    }
                }
            }
            if e.running.is_none() && e.paused.is_none() && e.due <= now {
                match self.launch(
                    e.spec.task.clone(),
                    e.cmd.clone().into_builder(),
                    e.spec.desktop,
                    true,
                ) {
                    Ok(job) => {
                        if e.spec.interval.is_none() {
                            continue;
                        }
                        e.running = Some(job.id);
                    }
                    Err(err) => {
                        e.error = Some(err.to_string());
                        e.paused = Some(Duration::ZERO);
                        self.notify(
                            format!("{} · запуск не удался", e.spec.task.name),
                            e.spec.desktop,
                        );
                    }
                }
            }
            self.schedules.insert(id, e);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn plan(interval: Option<u64>) -> ScheduleSpec {
        ScheduleSpec {
            task: TaskSpec {
                name: "test".into(),
                command: "sleep 0.1".into(),
                cwd: "/tmp".into(),
            },
            delay: 0,
            interval,
            desktop: false,
        }
    }
    #[test]
    fn one_shot_and_non_overlapping_repeats() {
        let mut s = Server::default();
        let cmd = CommandBuilder::new("/bin/sh");
        assert!(s.schedule(plan(Some(1)), cmd.clone()).is_err());
        s.schedule(plan(None), cmd.clone()).unwrap();
        s.schedule(plan(Some(5)), cmd).unwrap();
        s.tick();
        s.tick();
        assert_eq!(s.tasks.len(), 2);
        assert_eq!(s.schedules.len(), 1);
        let deadline = Instant::now() + Duration::from_secs(4);
        while s.tasks.values().any(|t| !t.reported) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
            s.tick();
        }
        let e = s.schedules.values_mut().next().unwrap();
        assert!(e.due > Instant::now());
        e.due = Instant::now();
        s.tick();
        assert_eq!(s.tasks.len(), 3);
        s.tasks.values().last().unwrap().stop();
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    #[test]
    fn idle_daemon_has_no_poll_deadline() {
        let mut s = Server::default();
        assert!(s.next_wake().is_none());
        let spec = ScheduleSpec {
            task: TaskSpec {
                name: "future".into(),
                command: "echo ok".into(),
                cwd: std::env::temp_dir(),
            },
            delay: 60,
            interval: None,
            desktop: false,
        };
        s.schedule(spec, CommandBuilder::new("sh")).unwrap();
        let wait = s.next_wake().expect("schedule needs a wake deadline");
        assert!(wait <= Duration::from_secs(60));
        assert!(wait > Duration::from_secs(0));
    }
}
