#![cfg(target_os = "linux")]
use portable_pty::CommandBuilder;
use std::{
    fs,
    path::PathBuf,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use xterm_core::{exchange, receive, Output, Reply, Request, TaskSpec};
use xterm_core::{transport, CommandSpec};

struct Fixture {
    root: PathBuf,
    child: Child,
}
impl Fixture {
    fn start() -> Self {
        let root = std::env::temp_dir().join(format!(
            "xt-fixture-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        use std::os::unix::fs::PermissionsExt;
        // Never send a real desktop notification from the test suite.
        let notify = root.join("notify-send");
        fs::write(
            &notify,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$XDG_CONFIG_HOME/notification\"\n",
        )
        .unwrap();
        fs::set_permissions(notify, fs::Permissions::from_mode(0o700)).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_xtermd"))
            .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
            .env("XDG_RUNTIME_DIR", &root)
            .env("XDG_CONFIG_HOME", &root)
            .spawn()
            .unwrap();
        Self { root, child }
    }
    fn socket(&self) -> transport::Stream {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            for dir in fs::read_dir(&self.root).unwrap().flatten() {
                if !dir.path().is_dir() {
                    continue;
                }
                for file in fs::read_dir(dir.path()).unwrap().flatten() {
                    if file
                        .path()
                        .extension()
                        .is_some_and(|e| e == "sock" || e == "endpoint")
                    {
                        if let Ok(stream) = transport::connect(&file.path()) {
                            stream
                                .set_read_timeout(Some(Duration::from_secs(5)))
                                .unwrap();
                            return stream;
                        }
                    }
                }
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn request(&self, r: Request) -> Reply {
        exchange(&mut self.socket(), &r).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
fn task_output_outlives_ipc_and_stop_ends_daemon() {
    let mut f = Fixture::start();
    let spec = TaskSpec {
        name: "job".into(),
        cwd: f.root.clone(),
        command: "printf ready; sleep 0.1; printf completed".into(),
    };
    let Reply::Pane(job) = f.request(Request::RunTask(
        spec,
        CommandSpec::from_builder(&CommandBuilder::new("/bin/sh")),
    )) else {
        panic!()
    };
    let Reply::Dashboard(stats) = f.request(Request::Dashboard) else {
        panic!()
    };
    assert_eq!(stats.pid, f.child.id());
    assert_eq!(stats.tasks.len(), 1);
    assert!(stats.panels.is_empty());
    let mut log = f.socket();
    exchange(&mut log, &Request::Attach(job.id)).unwrap();
    let mut text = vec![];
    loop {
        match receive::<Output>(&mut log).unwrap() {
            Output::Bytes(bytes) => text.extend(bytes),
            Output::Resize(_) => (),
            Output::Exit(_) => break,
        }
    }
    assert_eq!(text, b"readycompleted");
    assert!(matches!(f.request(Request::Stop), Reply::Ok));
    assert!(f.child.wait().unwrap().success());
}

#[test]
fn timer_runs_without_clients_and_reports_once() {
    let f = Fixture::start();
    let spec = xterm_core::ScheduleSpec {
        task: TaskSpec {
            name: "timer".into(),
            cwd: f.root.clone(),
            command: "printf done > result; exit 7".into(),
        },
        delay: 1,
        interval: Some(5),
        desktop: true,
    };
    f.request(Request::Schedule(
        spec,
        CommandSpec::from_builder(&CommandBuilder::new("/bin/sh")),
    ));
    let Reply::Schedules(plans) = f.request(Request::Schedules) else {
        panic!()
    };
    let id = plans[0].id;
    f.request(Request::PauseSchedule(id, true));
    thread::sleep(Duration::from_millis(1250));
    let path = f.root.join("result");
    assert!(!path.exists());
    f.request(Request::PauseSchedule(id, false));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "no task while disconnected");
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(fs::read_to_string(path).unwrap(), "done");
    let messages = loop {
        let Reply::Notifications(messages) = f.request(Request::Notifications) else {
            panic!()
        };
        if !messages.is_empty() {
            break messages;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(50));
    };
    let file = f.root.join("notification");
    loop {
        let text = fs::read_to_string(&file).unwrap_or_default();
        if text.contains("timer") {
            assert!(!text.contains("printf"));
            assert!(!text.contains("result"));
            break;
        }
        assert!(Instant::now() < deadline, "no notify-send");
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains("timer") && messages[0].contains('7'));
    assert!(matches!(f.request(Request::Notifications),Reply::Notifications(v) if v.is_empty()));
    assert!(
        matches!(f.request(Request::Schedules),Reply::Schedules(v) if v[0].running.is_none() && v[0].remaining>0)
    );
    f.request(Request::CancelSchedule(id));
    assert!(matches!(f.request(Request::Schedules),Reply::Schedules(v) if v.is_empty()));
}
