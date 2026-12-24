"""Run from repository root with python-xlib, Pillow, asyncssh, Xvfb, setxkbmap and xclip.
Use --management for the backup, task and workspace scenarios.
Use --visual for the dark and light gallery or --timing for X11 input latency.
Use --reference for the four workspace captures and --repaints for idle X Damage events.
Use --idle for warm launches, GUI CPU and memory on Linux.
Uses a new X server, HOME, shell cwd, daemon, host key and loopback SSH server.
Never inject input into the developer's desktop. Evidence stays in target/.
"""

import os, subprocess as sp, tempfile, shutil, socket, time, json, pathlib, sys, hashlib
from Xlib import X, XK, display
from Xlib.ext import xtest
from PIL import Image

exe = pathlib.Path(os.environ.get("XTERM_EXE", "target/debug/xterm")).resolve()
assert exe.is_file()
out = pathlib.Path(tempfile.mkdtemp(prefix="gui-", dir="target")).resolve()
print("Evidence", out, flush=True)
def free_port_block(start=24311, count=6):
    """Pick a free block of loopback ports so suites never collide with other runs."""
    first = int(os.environ.get("GUI_PORT_BASE", str(start)))
    for base in range(first, first + 400):
        held = []
        try:
            for port in range(base, base + count):
                sock = socket.socket()
                sock.bind(("127.0.0.1", port))
                held.append(sock)
            return base
        except OSError:
            pass
        finally:
            for sock in held:
                sock.close()
    raise RuntimeError("no free GUI port block")


PORT_BASE = free_port_block()
os.environ["GUI_PORT_BASE"] = str(PORT_BASE)
home = out / "home"
home.mkdir(mode=0o700)
config = home / "xterm-rs"
config.mkdir()
files = home / "files"
files.mkdir()
(files / "upload.txt").write_text("Upload test\n")
os.environ.update(
    HOME=str(home),
    XDG_RUNTIME_DIR=str(home),
    XDG_CONFIG_HOME=str(home),
    XDG_STATE_HOME=str(home),
    XDG_DATA_HOME=str(home),
    SHELL="/bin/bash",
    XTERM_SHELL="/bin/bash",
)
for v in [
    "WAYLAND_DISPLAY",
    "SSH_AUTH_SOCK",
    "XAUTHORITY",
    "BASH_ENV",
    "ENV",
    "XTERM_ASKPASS_ID",
]:
    os.environ.pop(v, None)


def system_tool(name, *args, **kwargs):
    env = os.environ.copy()
    binary = shutil.which(name)
    if not binary:
        binary = "/run/host/usr/bin/" + name
        env["LD_LIBRARY_PATH"] = "/run/host/usr/lib/x86_64-linux-gnu"
        if name == "Xvfb":
            args = (*args, "-xkbdir", "/run/host/usr/share/X11/xkb")
    return sp.Popen([binary, *args], env=env, **kwargs)


def wait(n=0.33):
    d.sync()
    time.sleep(n)


def press(key, down):
    code = d.keysym_to_keycode(XK.string_to_keysym(key))
    assert code, key
    xtest.fake_input(d, X.KeyPress if down else X.KeyRelease, code)


def chord(keys):
    keys = keys.replace("cs+", "Control_L+Shift_L+").split("+")
    for k in keys:
        press(k, 1)
    for k in keys[::-1]:
        press(k, 0)
    wait()


def type_text(text):
    lower = "1234567890-=[];'.,/\\`"
    upper = '!@#$%^&*()_+{}:"><?|~'
    for ch in text:
        shift = ch in upper or ch.isupper()
        c = lower[upper.index(ch)] if ch in upper else ch.lower()
        code = d.keysym_to_keycode(ord(c))
        assert code, ch
        if shift:
            press("Shift_L", 1)
        for event in [X.KeyPress, X.KeyRelease]:
            xtest.fake_input(d, event, code)
        if shift:
            press("Shift_L", 0)
    wait()


def window():
    return next(
        (
            w
            for w in root.query_tree().children
            if w.get_geometry().width > 400 and w.get_attributes().map_state == 2
        ),
        None,
    )


def snap(name):
    wait(0.2)
    w = window()
    g = w.get_geometry()
    im = Image.frombytes(
        "RGB",
        (g.width, g.height),
        w.get_image(0, 0, g.width, g.height, X.ZPixmap, 0xFFFFFFFF).data,
        "raw",
        "BGRX",
    )
    im.save(out / (name + ".png"))
    return im


def click(x, y):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y)
    wait(0.1)
    xtest.fake_input(d, X.ButtonPress, 1)
    wait(0.09)
    xtest.fake_input(d, X.ButtonRelease, 1)
    wait()


def drag(x1, y1, x2, y2, settle=0.6):
    xtest.fake_input(d, X.MotionNotify, x=x1, y=y1)
    wait(0.12)
    xtest.fake_input(d, X.ButtonPress, 1)
    wait(0.15)
    steps = 16
    for i in range(1, steps + 1):
        xtest.fake_input(d, X.MotionNotify,
                         x=int(x1 + (x2 - x1) * i / steps),
                         y=int(y1 + (y2 - y1) * i / steps))
        d.sync()
        time.sleep(0.025)
    wait(0.18)
    xtest.fake_input(d, X.ButtonRelease, 1)
    wait(settle)


def wheel(x, y, clicks, button=5):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y)
    wait(0.08)
    for _ in range(clicks):
        xtest.fake_input(d, X.ButtonPress, button)
        xtest.fake_input(d, X.ButtonRelease, button)
        d.sync()
        time.sleep(0.04)
    wait(0.3)


def saved_session():
    chord("cs+s")
    wait(0.35)
    return json.loads((config / "session.json").read_text())


def tabs_audit():
    """Real pointer/keyboard acceptance for tab drag, wrap-around and exit close."""
    (config / "preferences.json").write_text(json.dumps(dict(
        updates=dict(auto=False),
        appearance=dict(english=True, close_behavior=2, theme_mode="dark"),
    )))
    launch()
    resize(1000, 700)
    wait(0.5)
    snap("tabs-initial")
    for _ in range(3):
        chord("cs+t")
        wait(0.8)
    deadline = time.time() + 8
    while len(sessions()) < 4 and time.time() < deadline:
        time.sleep(0.1)
    assert len(sessions()) == 4, sessions()
    snap("tabs-created")
    # Save session and inspect order/titles.
    state = saved_session()
    assert len(state["tabs"]) == 4 and state["current"] == 3, state
    names = [t["name"] for t in state["tabs"]]
    assert names == ["bash 1", "bash 2", "bash 3", "bash 4"], names
    print("tabs names", names, "title", window().get_wm_name(), flush=True)
    # Wrap-around navigation: last -> first -> last.
    chord("Alt_L+Right")
    wait(0.5)
    state = saved_session()
    assert state["current"] == 0, state["current"]
    chord("Alt_L+Left")
    wait(0.5)
    state = saved_session()
    assert state["current"] == 3, state["current"]
    snap("tabs-wrapped")
    # Drag first tab onto third tab position (real X11 drag).
    drag(348, 23, 576, 23)
    wait(0.5)
    snap("tabs-reordered")
    state = saved_session()
    assert [t["name"] for t in state["tabs"]] == [
        "bash 2", "bash 3", "bash 1", "bash 4"
    ], state["tabs"]
    assert state["current"] == 3, state["current"]
    print("after drag", [t["name"] for t in state["tabs"]], state["current"], flush=True)
    # Drag the active last tab to the first slot; the active tab follows.
    drag(690, 23, 348, 23)
    wait(0.5)
    snap("tabs-active-reordered")
    state = saved_session()
    assert [t["name"] for t in state["tabs"]] == [
        "bash 4", "bash 2", "bash 3", "bash 1"
    ], state["tabs"]
    assert state["current"] == 0, state["current"]
    print("after active drag", [t["name"] for t in state["tabs"]], state["current"], flush=True)
    # Exit active shell closes its tab.
    before = len(sessions())
    type_text("exit")
    chord("Return")
    deadline = time.time() + 6
    while len(sessions()) >= before and time.time() < deadline:
        time.sleep(0.1)
    wait(0.5)
    snap("tabs-after-exit")
    state = saved_session()
    assert [t["name"] for t in state["tabs"]] == [
        "bash 2", "bash 3", "bash 1"
    ], state["tabs"]
    assert state["current"] == 0, state["current"]
    assert len(sessions()) == 3, sessions()
    print("after exit", [t["name"] for t in state["tabs"]], state["current"], len(sessions()), flush=True)
    close()
    gui.wait(8)


def settings_audit():
    """Exercise appearance material, gallery selection, save and restart persistence."""
    (config / "preferences.json").write_text(json.dumps(dict(
        updates=dict(auto=False),
        appearance=dict(english=True, close_behavior=2, theme_mode="dark"),
    )))
    launch()
    resize(1360, 870)
    chord("Control_L+comma")
    wait(0.6)
    snap("audit-settings-top")
    click(774, 294)  # Liquid Glass material
    wait(0.4)
    snap("audit-settings-glass-draft")
    click(945, 520)  # Graphite theme card
    wait(0.4)
    snap("audit-settings-theme-draft")
    wheel(900, 600, 34, 5)
    snap("audit-settings-bottom")
    click(1297, 808)  # Save
    wait(1.0)
    saved = json.loads((config / "preferences.json").read_text())["appearance"]
    assert saved["appearance_mode"] == "liquid_glass", saved
    assert saved["app_theme"] == "graphite", saved
    snap("audit-settings-saved")
    close()
    gui.wait(5)
    launch()
    resize(1360, 870)
    snap("audit-restart")
    again = json.loads((config / "preferences.json").read_text())["appearance"]
    assert again["appearance_mode"] == "liquid_glass" and again["app_theme"] == "graphite"
    chord("Control_L+comma")
    wait(0.6)
    snap("audit-restart-settings")
    close()
    gui.wait(5)
    print("settings save and restart persistence passed", flush=True)


def close():
    from Xlib.protocol import event

    w = window()
    w.send_event(
        event.ClientMessage(
            window=w,
            client_type=d.intern_atom("WM_PROTOCOLS"),
            data=(32, [d.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
        )
    )
    wait(0.55)


def launch():
    global gui
    gui = sp.Popen([exe], cwd=files)
    for _ in range(100):
        if window():
            break
        assert gui.poll() is None
        time.sleep(0.1)
    window().set_input_focus(X.RevertToParent, X.CurrentTime)
    wait(0.7)


def sessions():
    return sp.check_output([exe, "--list"], text=True).splitlines()


def shutdown():
    pids = [int(row.split()[1]) for row in sessions() if row.split()[1].isdigit()]
    close()
    snap("exit")
    # Exit dialog: "Stop all and exit" (right-hand primary action).
    click(652, 400)
    gui.wait(8)
    wait(0.5)
    assert not list(home.glob("xterm-rs-*/v1-*.sock"))
    assert not any(pathlib.Path(f"/proc/{pid}").exists() for pid in pids)


def clipboard():
    p = system_tool("xclip", "-sel", "clip", "-o", stdout=sp.PIPE)
    return p.communicate(timeout=2)[0].decode()


def forwarding():
    for port in [PORT_BASE + 2, PORT_BASE + 3, PORT_BASE + 4]:
        with socket.create_connection(("127.0.0.1", port), 3) as s:
            if port == PORT_BASE + 4:
                s.sendall(b"\x05\x01\x00")
                assert s.recv(2) == b"\x05\x00"
                s.sendall(b"\x05\x01\x00\x01\x7f\x00\x00\x01" + (PORT_BASE + 1).to_bytes(2))
                assert s.recv(10, socket.MSG_WAITALL)[1] == 0
            b = os.urandom(256)
            s.sendall(b)
            assert s.recv(256, socket.MSG_WAITALL) == b
            print(port, "passed", flush=True)


def idle():
    """Ten new profiles with warm binaries on Linux. Only count the GUI process."""
    import statistics
    from Xlib.protocol import event

    samples = []
    for _ in range(10):
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            profile = pathlib.Path(tmp)
            prefs = profile / "xterm-rs"
            prefs.mkdir()
            _appearance = dict(close_behavior=2)
            if os.environ.get("XTERM_GLASS") == "1":
                _appearance.update(appearance_mode="liquid_glass", glass_intensity=70,
                                   surface_opacity=84, blur_intensity=55)
            (prefs / "preferences.json").write_text(json.dumps(
                dict(appearance=_appearance, updates=dict(auto=False))
            ))
            env = dict(os.environ, HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_RUNTIME_DIR=tmp,
                       XDG_STATE_HOME=tmp)
            start = time.perf_counter()
            proc = sp.Popen([exe], env=env)
            try:
                while not (w := window()):
                    assert time.perf_counter() - start < 10 and proc.poll() is None
                    time.sleep(.005)
                shown = time.perf_counter() - start
                w.set_input_focus(X.RevertToParent, X.CurrentTime)
                d.sync()
                for c in "echo yes > ~/ok":
                    key = {" ": "space", "/": "slash", ">": "period", "~": "grave"}.get(c, c)
                    if c in ">~":
                        press("Shift_L", 1)
                    press(key, 1)
                    press(key, 0)
                    if c in ">~":
                        press("Shift_L", 0)
                press("Return", 1)
                press("Return", 0)
                d.sync()
                while not (profile / "ok").exists():
                    assert time.perf_counter() - start < 3
                    time.sleep(.005)
                shell = time.perf_counter() - start
                time.sleep(.6)
                info = pathlib.Path(f"/proc/{proc.pid}")

                def ticks():
                    return sum(map(int, (info / "stat").read_text().split()[13:15]))

                initial = ticks()
                time.sleep(2)
                cpu = (ticks() - initial) / os.sysconf("SC_CLK_TCK") * 50
                rss = int((info / "status").read_text().split("VmRSS:")[1].split()[0])
                start = time.perf_counter()
                w.send_event(event.ClientMessage(
                    window=w, client_type=d.intern_atom("WM_PROTOCOLS"),
                    data=(32, [d.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
                ))
                d.sync()
                assert proc.wait(5) == 0
                while list(profile.glob("xterm-rs-*/v1-*.sock")):
                    assert time.perf_counter() - start < 5
                    time.sleep(.005)
                samples.append([round(shown * 1000), round(shell * 1000), cpu, rss,
                                round((time.perf_counter() - start) * 1000)])
                print(samples[-1], flush=True)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait()
                    sp.run([exe, "--stop-daemon"], env=env)
    for name, col in zip(("window_ms", "command_ms", "cpu_pct", "rss_kib", "exit_ms"),
                         zip(*samples)):
        print(name, "median", statistics.median(col), "max", max(col))


def timing():
    launch()
    chord("cs+t")
    w = window()
    def pixels(box):
        return w.get_image(*box, X.ZPixmap, 0xFFFFFFFF).data
    for name, keys, box, back in [
        ("hosts", "cs+j", (230,60,380,100), "Escape"),
        ("settings", "Control_L+comma", (230,60,380,100), "Escape"),
        ("dialog", "cs+q", (310,240,380,190), "Escape"),
        ("tabs", "Alt_L+Left", (240,4,270,34), "Alt_L+Right"),
    ]:
        times = []
        for i in range(12):
            wait(.22)
            before = pixels(box)
            start = time.perf_counter()
            combo = keys.replace("cs+", "Control_L+Shift_L+").split("+")
            for k in combo:
                press(k, 1)
            for k in reversed(combo):
                press(k, 0)
            d.sync()
            while pixels(box) == before:
                assert time.perf_counter()-start < 2, name
                time.sleep(.002)
            times.append(round(1000*(time.perf_counter()-start),1))
            wait(.22)
            chord(back)
        print(name, sorted(times), flush=True)
    chord("cs+F12")
    gui.wait(4)
    sp.run([exe,"--stop-daemon"],check=True)


def resize(width, height):
    window().configure(width=width, height=height)
    wait()


def reference_fixtures():
    # Use a private, read-only CLI fixture. Never call a live engine.
    tools = home / "bin"
    tools.mkdir(exist_ok=True)
    docker = tools / "docker"
    docker.write_text("""#!/bin/sh
case "$1" in
version) echo 'Docker version 27.1 (fixture)' ;;
ps) case "$*" in *--filter*) exit 0;; esac
cat <<'EOF'
d0a1039cfed0	web-gateway	nginx:stable-alpine	running	Up 3 hours	0.0.0.0:8443->443/tcp
7ad0f3ae5bed	analytics-primary	postgres:16.4	running	Up 2 days	127.0.0.1:5432->5432/tcp
24998dd98ffc	staging-api-with-a-very-long-container-name	registry.local/infrastructure/long-service-name:2026.12	running	Up 23 minutes	0.0.0.0:9081->8080/tcp, 0.0.0.0:9181->9090/tcp
7fd77b254ff3	cache	redis:7-alpine	exited	Exited (0) 3 hours ago	6379/tcp
EOF
;;
images) printf 'nginx\tstable-alpine\td0a1039cfed0\t93MB\n' ;;
*) exit 1 ;;
esac
""")
    docker.chmod(0o700)
    os.environ["PATH"] = str(tools) + os.pathsep + os.environ["PATH"]
    hosts = [
        dict(id=i, name=name, host=f"192.0.2.{i}", user="ops", port=22,
             auth=["agent", "key", "password"][i % 3], tags=["linux", "edge"],
             folder=["Lab", "Production"][i % 2], favorite=i in (1, 4))
        for i, name in enumerate(["Edge gateway", "Build runner", "Metrics",
                                  "PostgreSQL", "Резервный узел", "Sandbox"], 1)
    ]
    (config / "ssh.json").write_text(json.dumps(hosts))


def repaint_probe():
    """Count X Damage rectangles on an idle and then hidden workspace."""
    from Xlib.ext import damage
    reference_fixtures()
    (config / "preferences.json").write_text(json.dumps(dict(
        updates=dict(auto=False), appearance=dict(english=True, close_behavior=2)
    )))
    launch()
    resize(1360, 870)
    d.damage_query_version()
    w = window()
    token = w.damage_create(damage.DamageReportRawRectangles)
    for name, action in [("terminal", None), ("hosts", "cs+j"), ("keys", 336),
                         ("sftp", 401), ("containers", 581), ("backup", 613)]:
        if isinstance(action, int):
            click(68, action)
        elif action:
            chord(action)
        wait(1)
        snap(name)
        d.sync()
        while d.pending_events():
            d.next_event()
        info = pathlib.Path(f"/proc/{gui.pid}")

        def ticks():
            return sum(map(int, (info / "stat").read_text().split()[13:15]))

        initial = ticks()
        wait(3)
        cpu = (ticks() - initial) / os.sysconf("SC_CLK_TCK") * 100 / 3
        rss = int((info / "status").read_text().split("VmRSS:")[1].split()[0])
        d.sync()
        count = 0
        while d.pending_events():
            event = d.next_event()
            if getattr(event, "damage", None) == token:
                count += 1
        print(name, "damage events", count, "CPU", round(cpu, 2), "RSS KiB", rss, flush=True)
    d.damage_destroy(token)
    close()
    gui.wait(5)


def gallery():
    """Capture the full redesigned workspace gallery in both themes."""
    reference_fixtures()
    (config / "snippets.json").write_text(json.dumps([
        dict(id=1, name="Docker template", description="Compose up on the edge host",
             folder="Deploy", tags=["docker", "edge"],
             command="docker compose -f /srv/app/compose.yml up -d"),
        dict(id=2, name="Disk pressure", description="Top directories by usage",
             folder="Diagnostics", tags=["disk"], favorite=True,
             command="du -xh --max-depth=1 / | sort -h | tail -n 15"),
        dict(id=3, name="Parameterized", description="Echo a deploy target",
             parameterized=True, parameters=[dict(name="target", default="staging")],
             command="echo @{target}"),
    ]))
    tunnels_path = config / "tunnels.json"
    if not tunnels_path.exists():
        tunnels_path.write_text(json.dumps([
            dict(id=1, name="Postgres staging", host_id=1, kind="local", bind="127.0.0.1",
                 listen=15432, dest_host="db.internal", dest_port=5432, group="Data",
                 favorite=True, auto_reconnect=True, on_startup=False),
            dict(id=2, name="SOCKS lab", host_id=2, kind="socks", bind="127.0.0.1",
                 listen=1080, dest_host="", dest_port=0, group="Data",
                 favorite=False, auto_reconnect=False, on_startup=False),
        ]))
    pages = [
        ("hosts", "cs+j", None),
        ("keychain", "cs+F8", None),
        ("tunnels", "cs+F6", None),
        ("sftp", "Control_L+Alt_L+s", None),
        ("snippets", "cs+k", None),
        ("snippets-page", "Control_L+Alt_L+k", None),
        ("containers", "cs+F9", None),
        ("backup", "Control_L+Alt_L+b", None),
        ("profiles", "cs+n", None),
        ("logs", "cs+F7", None),
        ("tasks", "cs+F3", None),
        ("daemon", "cs+F4", None),
        ("settings", "Control_L+comma", None),
        ("workspaces", "cs+F2", None),
        ("projects", "cs+F5", None),
        ("updates", "Control_L+Alt_L+u", None),
        ("blocks", "cs+m", None),
        ("palette", "cs+p", None),
    ]
    for theme in ("dark", "light"):
        light = theme == "light"
        (config / "preferences.json").write_text(json.dumps(dict(
            updates=dict(auto=False),
            appearance=dict(english=True, theme_mode=theme, close_behavior=2,
                            sidebar=True, reduce_motion=light),
        )))
        launch()
        resize(1360, 870)
        snap("terminal-" + theme)
        click(30, 31)  # collapse sidebar via mascot toggle
        wait(0.35)
        snap("sidebar-collapsed-" + theme)
        click(30, 31)
        wait(0.35)
        snap("sidebar-expanded-" + theme)
        for name, key, _ in pages:
            chord("Escape")
            chord(key)
            wait(0.35)
            snap(name + "-" + theme)
            if theme == "dark" and name == "snippets":
                click(1300, 78)
                snap("snippets-editor-dark")
                click(1345, 78)
            if theme == "dark" and name == "tunnels":
                click(1226, 166)
                wait(0.4)
                snap("tunnels-guided-dark")
            if theme == "dark" and name == "containers":
                click(1226, 257)
                wait(0.3)
                snap("containers-create-dark")
            if theme == "dark" and name == "settings":
                click(300, 423)
                wait(0.7)
                snap("settings-diagnostics-dark")
                click(315, 383)
                wait(0.4)
                snap("shortcuts-dark")
                resize(780, 640)
                wait(0.4)
                snap("shortcuts-small-dark")
                resize(1360, 870)
                click(315, 222)
                wait(0.4)
        chord("Escape")
        if theme == "dark":
            chord("cs+r")
            snap("dialog-rename-dark")
            chord("Escape")
            # Close the side panels left open by the blocks/snippets captures.
            chord("cs+m")
            chord("cs+k")
            wait(0.3)
            for name, key in [("hosts", "cs+j"), ("containers", "cs+F9"),
                              ("settings", "Control_L+comma"), ("tasks", "cs+F3")]:
                chord("Escape")
                chord(key)
                resize(820, 610)
                snap(name + "-small-dark")
                resize(1360, 870)
        close()
        gui.wait(5)
    # Liquid Glass captures (dark + light) for visual acceptance.
    for theme in ("dark", "light"):
        (config / "preferences.json").write_text(json.dumps(dict(
            updates=dict(auto=False),
            appearance=dict(english=True, theme_mode=theme, close_behavior=2,
                            sidebar=True, appearance_mode="liquid_glass",
                            glass_intensity=70, surface_opacity=84, blur_intensity=55),
        )))
        launch()
        resize(1360, 870)
        snap("glass-terminal-" + theme)
        click(30, 31)
        wait(0.35)
        snap("glass-sidebar-collapsed-" + theme)
        click(30, 31)
        wait(0.35)
        chord("Escape")
        wait(0.2)
        chord("Control_L+comma")
        wait(0.8)
        snap("glass-settings-" + theme)
        chord("Escape")
        chord("Control_L+Alt_L+s")
        wait(0.3)
        snap("glass-sftp-" + theme)
        close()
        gui.wait(5)


def keychain_sftp():
    """Imported Keychain identity authenticates SFTP via stable key_id."""
    config.mkdir(parents=True, exist_ok=True)
    keydir = config / "ssh-keys"
    keydir.mkdir(exist_ok=True)
    key = keydir / "imported_ed25519"
    subprocess = sp
    subprocess.run(
        ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "fixture", "-f", str(key)],
        check=True,
    )
    pub = pathlib.Path(str(key) + ".pub").read_text().strip()
    (home / "remote" / "authorized_keys").write_text(pub + "\n")
    fp_out = subprocess.check_output(["ssh-keygen", "-lf", str(key) + ".pub"], text=True)
    fp = next((t for t in fp_out.split() if t.startswith("SHA256:")), "")
    (config / "keys.json").write_text(json.dumps([dict(
        id=42, name="imported", private_path=str(key), public_path=str(key) + ".pub",
        key_type="ED25519", fingerprint=fp, comment="fixture", encrypted=False,
        folder="Lab", favorite=True, created=1,
    )]))
    (config / "ssh.json").write_text(json.dumps([dict(
        id=7, name="Key SFTP", host="127.0.0.1", port=PORT_BASE, user="tester",
        identity="", key_id=42, auth="key", folder="Lab",
        forwards=[], socks=None, domains="", reconnect=True,
    )]))
    (config / "preferences.json").write_text(json.dumps(dict(
        updates=dict(auto=False), appearance=dict(english=True, close_behavior=2),
    )))
    # Large file for a real active-transfer capture and integrity assertion.
    big = home / "files" / "big.bin"
    with big.open("wb") as fh:
        for _ in range(24):
            fh.write(os.urandom(1024 * 1024))
    big_hash = hashlib.sha256(big.read_bytes()).hexdigest()
    log = out / "server.log"
    launch()
    resize(1360, 870)
    chord("Control_L+Alt_L+s")
    wait(0.4)
    snap("keychain-sftp-before")
    # Connect button: find via screenshot layout (right connect card).
    click(1075, 405)
    wait(1.5)
    snap("keychain-sftp-connected")
    text = log.read_text()
    assert text.count("public key verification") >= 1, text[-500:]
    # Manual local path to ~/files and real drag upload of a 24 MiB file.
    click(720, 130)
    chord("Control_L+a")
    type_text(str(home / "files"))
    chord("Return")
    wait(0.6)
    drag(320, 230, 1060, 400, settle=0.05)
    wait(0.12)
    snap("keychain-sftp-transfer-active")
    deadline = time.time() + 25
    remote_big = home / "remote" / "big.bin"
    while time.time() < deadline and (not remote_big.exists() or remote_big.stat().st_size != big.stat().st_size):
        wait(0.1)
    assert remote_big.exists() and remote_big.stat().st_size == big.stat().st_size, "large transfer failed"
    assert hashlib.sha256(remote_big.read_bytes()).hexdigest() == big_hash, "file integrity mismatch"
    snap("keychain-sftp-transfer-done")
    wait(0.3)
    # Restart application and reconnect using the same saved key_id.
    chord("Control_L+Alt_L+s")
    close()
    gui.wait(5)
    launch()
    resize(1360, 870)
    chord("Control_L+Alt_L+s")
    wait(0.4)
    click(1075, 405)
    wait(1.5)
    snap("keychain-sftp-restarted")
    assert log.read_text().count("public key verification") >= 2, log.read_text()[-500:]
    close()
    gui.wait(5)


def exercise():
    literal = "echo 'Привет {{.Name}} ${PATH}' > ~/marker"
    (config / "snippets.json").write_text(
        json.dumps(
            [
                dict(id=1, name="Docker template", command=literal),
                dict(
                    id=2,
                    name="Parameterized",
                    parameterized=True,
                    parameters=[dict(name="test", default="ok")],
                    command="echo @{test}",
                ),
            ]
        )
    )
    _appearance = dict(english=True)
    if os.environ.get("XTERM_GLASS") == "1":
        _appearance.update(appearance_mode="liquid_glass", glass_intensity=70,
                           surface_opacity=84, blur_intensity=55)
    (config / "preferences.json").write_text(
        json.dumps(dict(updates=dict(auto=False), appearance=_appearance))
    )
    (home / "remote" / "sub").mkdir(exist_ok=True)
    (home / "remote" / "sub" / "deep.txt").write_text("deep\n")
    trusted = (config / "known_hosts").read_bytes()
    (config / "known_hosts").unlink()
    if "--keychain" in sys.argv:
        keychain_sftp()
        return
    if "--settings-audit" in sys.argv:
        settings_audit()
        return
    if "--gallery" in sys.argv:
        gallery()
        return
    if "--repaints" in sys.argv:
        repaint_probe()
        return
    if "--tabs" in sys.argv:
        tabs_audit()
        return
    if "--reference" in sys.argv:
        reference_fixtures()
        (config / "preferences.json").write_text(json.dumps(dict(
            updates=dict(auto=False), appearance=dict(english=True, close_behavior=2)
        )))
        launch()
        resize(1360, 870)
        chord("cs+j")
        snap("directory")
        resize(760, 625)
        snap("directory-small")
        resize(1360, 870)
        click(65, 336)
        snap("keychain-empty")
        click(303, 166)
        click(943, 322)
        type_text("workstation")
        click(775, 536)
        wait(1.2)
        assert json.loads((config / "keys.json").read_text())[0]["key_type"] == "ED25519"
        click(350, 359)
        snap("identity")
        click(414, 166)
        snap("import-form")
        click(65, 401)
        snap("missing-key")
        original = (config / "ssh.json").read_bytes()
        chord("Escape")
        chord("cs+F9")
        wait(1)
        snap("table")
        click(360, 302)
        type_text("staging-api")
        snap("filter")
        chord("Control_L+a")
        chord("BackSpace")
        resize(760, 625)
        snap("table-small")
        resize(1360, 870)
        click(67, 613)
        snap("history")
        click(390, 169)
        snap("create")
        click(487, 169)
        snap("schedule")
        click(579, 169)
        snap("restore-form")
        assert original == (config / "ssh.json").read_bytes()
        close()
        gui.wait(5)
        (config / "preferences.json").write_text(json.dumps(dict(
            updates=dict(auto=False),
            appearance=dict(english=True, close_behavior=2, theme_mode="light"),
        )))
        launch()
        resize(1360, 870)
        chord("cs+j")
        snap("directory-light")
        click(65, 336)
        click(350, 359)
        snap("identity-light")
        click(65, 401)
        snap("missing-key-light")
        chord("Escape")
        chord("cs+F9")
        wait(1)
        snap("table-light")
        click(67, 613)
        snap("history-light")
        assert original == (config / "ssh.json").read_bytes()
        close()
        gui.wait(5)
        return
    if "--visual" in sys.argv:
        names = ["Edge gateway", "Build runner", "Metrics", "PostgreSQL",
                 "Резервный узел", "Sandbox", "Web frontend", "Worker"]
        hosts = [
            dict(id=i, name=name, host=f"192.0.2.{i}", user="ops", port=22,
                 auth=["agent", "password", "key"][i % 3],
                 tags=[["nginx", "linux", "bsd"][i % 3]],
                 folder=["Lab", "Production"][i % 2], favorite=i in (1, 4))
            for i, name in enumerate(names, 1)
        ]
        (config / "ssh.json").write_text(json.dumps(hosts))
        for theme in ("dark", "light"):
            light = theme == "light"
            appearance = dict(english=not light, theme_mode=theme, reduce_motion=light,
                              close_behavior=2, sidebar=True)
            (config / "preferences.json").write_text(
                json.dumps(dict(updates=dict(auto=False), appearance=appearance))
            )
            launch()
            window().configure(width=1280, height=840)
            wait()
            chord("cs+j")
            snap("hosts-" + theme)
            chord("Escape")
            chord("Control_L+comma")
            snap("settings-" + theme)
            chord("Escape")
            click(25, 27)
            snap("rail-" + theme)
            click(25, 27)
            window().configure(width=820, height=610)
            wait()
            chord("cs+j")
            snap("small-" + theme)
            chord("Escape")
            close()
            gui.wait(5)
        return
    if "--idle" in sys.argv:
        idle()
        return
    if "--timing" in sys.argv:
        timing()
        return
    if "--management" in sys.argv:
        launch()
        extra()
        shutdown()
        job = int((home / "jobpid").read_text())
        assert not pathlib.Path(f"/proc/{job}").exists()
        print("Backup restore, background task, workspace and shutdown passed")
        return
    launch()
    chord("cs+t")
    assert len(sessions()) == 2
    chord("cs+q")
    chord("Escape")
    assert len(sessions()) == 2
    chord("cs+q")
    chord("Tab")
    chord("Return")
    assert len(sessions()) == 2
    chord("cs+q")
    snap("confirm")
    chord("Return")
    assert len(sessions()) == 1
    chord("cs+d")
    assert len(sessions()) == 2
    chord("cs+w")
    chord("space")
    assert len(sessions()) == 1
    chord("Tab")
    chord("Return")
    for command in [
        "cat /etc/os-release",
        "ls -la /usr/local/bin",
        "cd /var/log",
        'grep -R "test" /tmp',
        "docker ps --format '{{.Names}}'",
        "ssh tester@localhost",
        "echo ${HOME} | cat",
    ]:
        # Only the first three commands run. Use comments for network and expensive commands.
        type_text(
            ("# " if command.startswith(("grep", "docker", "ssh")) else "") + command
        )
        chord("Return")
    import random

    body = "".join(
        random.Random(123).choices(
            "abcdeABCDEFGHIJKLMNOPQRSTUVWXYZ_0123456789/\\?!:;,.+-=[]{}|$#()@^*", k=640
        )
    )
    type_text("printf %s '" + body + "' > ~/random")
    chord("Return")
    wait()
    assert (home / "random").read_text() == body
    (home / "raw.py").write_text("""import os,tty,termios,pathlib
initial=termios.tcgetattr(0)
try:
 tty.setraw(0)
 raw=b""
 while len(raw)<4:raw+=os.read(0,4-len(raw))
 (pathlib.Path.home()/"received").write_bytes(raw)
finally:termios.tcsetattr(0,termios.TCSANOW,initial)
""")
    type_text("python3 ~/raw.py")
    chord("Return")
    for letter in "cdzr":
        chord("Control_L+" + letter)
    assert (home / "received").read_bytes() == bytes([3, 4, 26, 18])
    type_text("stty size > ~/size")
    chord("Return")
    initial = snap("typing")
    chord("cs+equal")
    type_text("stty size > ~/zoom")
    chord("Return")
    zoom = snap("zoom")
    assert (
        initial.crop((0, 0, 200, 635)).tobytes()
        == zoom.crop((0, 0, 200, 635)).tobytes()
    )
    assert (home / "size").read_text() != (home / "zoom").read_text()
    chord("Control_L+0")
    type_text("stty size > ~/reset")
    chord("Return")
    assert (home / "size").read_text() == (home / "reset").read_text()
    assert "action=Settings" not in (config / "logs/application.log").read_text()
    assert (
        system_tool(
            "setxkbmap", "-layout", "us,ru", "-option", "grp:alt_shift_toggle"
        ).wait()
        == 0
    )
    wait()
    type_text("echo ")
    chord("Alt_L+Shift_L")
    type_text("ghbdtn")
    chord("Alt_L+Shift_L")
    type_text(" > ~/layout")
    chord("Return")
    assert (home / "layout").read_text().strip() == "привет"
    type_text("echo pasted > ~/paste")
    chord("Control_L+c")
    assert not (home / "paste").exists()
    p = system_tool("xclip", "-sel", "clip", "-i", "-loops", "1", stdin=sp.PIPE)
    p.stdin.write(b"echo pasted > ~/paste")
    p.stdin.close()
    wait()
    chord("cs+v")
    chord("Return")
    assert (home / "paste").read_text() == "pasted\n"
    chord("cs+k")
    snap("snippets")
    # Snippets quick panel cards (1000x700 test window): Docker template is
    # first, Parameterized second; card actions sit at the bottom right.
    click(685, 270)
    assert clipboard() == literal
    click(727, 270)
    snap("insert")
    assert not (home / "marker").exists()
    click(310, 279)
    chord("Return")
    assert (home / "marker").read_text() == "Привет {{.Name}} ${PATH}\n"
    (home / "marker").unlink()
    click(764, 270)
    snap("run")
    assert not (home / "marker").exists()
    click(388, 389)
    assert (home / "marker").read_text() == "Привет {{.Name}} ${PATH}\n"
    click(685, 386)
    snap("parameters")
    # Continue accepts default parameter values and copies the expanded command.
    click(412, 430)
    assert clipboard() == "echo ok"
    click(841, 65)
    print("keyboard, zoom and snippets passed", flush=True)
    resize(1360, 870)
    chord("cs+j")
    click(270, 150)
    click(510, 230)
    type_text("lab")
    chord("Tab")
    type_text("127.0.0.1")
    chord("Tab")
    type_text("tester")
    # Host editor rows at 1360x870: Port SSH at y=417, Method at y=493,
    # Password field appears below Method, Save host / Test connection at y=693.
    click(480, 417)
    chord("Control_L+a")
    type_text(str(PORT_BASE))
    chord("Return")
    click(510, 493)
    wait(0.3)
    click(580, 618)  # Password / keyboard-interactive option
    wait(0.3)
    click(510, 536)
    type_text("temporary")
    click(292, 693)
    click(876, 693)
    wait(0.8)
    snap("trust")
    # Explicitly click "Trust this key" (default focus stays on the safe Cancel).
    click(628, 494)
    needle = trusted.split()[2]
    deadline = time.time() + 4
    while time.time() < deadline:
        wait(0.15)
        if needle in (config / "known_hosts").read_bytes():
            break
    actual = (config / "known_hosts").read_bytes()
    assert needle in actual, (needle, actual)
    click(510, 230)
    chord("Control_L+a")
    type_text("lab edited")
    click(270, 691)
    snap("editor")
    host = json.loads((config / "ssh.json").read_text())[0]
    assert (
        host["name"] == "lab edited"
        and host["auth"] == "password"
        and "temporary" not in str(host)
    )
    click(395, 691)
    wait(0.8)
    snap("ssh")
    assert "auth True" in (out / "server.log").read_text()
    resize(1000, 700)
    shutdown()
    (config / "tunnels.json").write_text(
        json.dumps(
            [
                dict(
                    id=i + 1,
                    name=name,
                    kind=name,
                    host_id=host["id"],
                    bind="127.0.0.1",
                    listen=PORT_BASE + 2 + i,
                    dest_host="127.0.0.1",
                    dest_port=PORT_BASE + 1,
                    group="Lab",
                )
                for i, name in enumerate(("local", "remote", "socks"))
            ]
        )
    )
    launch()
    resize(1360, 870)
    chord("cs+j")
    snap("hosts")
    click(761, 352)
    wait(0.7)
    assert (out / "server.log").read_text().count("auth True") >= 2
    type_text("cat /etc/os-release")
    chord("Return")
    snap("restart")
    resize(1000, 700)
    chord("cs+F6")
    # Start each forwarding rule (local, remote, SOCKS) in the 1000x700 layout.
    for y in (306, 393, 482):
        click(570, y)
        wait(0.4)
    wait(0.8)
    snap("tunnels")
    forwarding()
    resize(1360, 870)
    click(75, 330)
    click(303, 166)  # Generate key
    wait(0.3)
    click(800, 325)
    type_text("demo")
    click(760, 539)
    wait(0.7)
    rec = json.loads((config / "keys.json").read_text())[0]
    assert rec["key_type"] == "ED25519"
    click(323, 345)  # select the generated identity in the list
    snap("keychain")
    click(804, 303)  # Deploy tab
    wait(0.2)
    click(772, 391)  # host selector
    wait(0.2)
    click(816, 424)  # choose lab edited (closes selector)
    wait(0.2)
    click(820, 423)  # Deploy and verify key
    wait(1)
    snap("deployment")
    assert (
        pathlib.Path(rec["public_path"]).read_text().strip()
        == (home / "remote/authorized_keys").read_text().strip()
    )
    assert "public key verification" in (out / "server.log").read_text()
    click(416, 166)  # Import key
    wait(0.3)
    click(800, 325)  # Name
    type_text("public")
    click(800, 444)  # Key file path
    type_text(rec["public_path"])
    click(760, 491)  # Import key file
    wait(0.6)
    snap("import")
    imported = json.loads((config / "keys.json").read_text())[1]
    assert (
        not imported["private_path"] and imported["fingerprint"] == rec["fingerprint"]
    )
    forwarding()
    click(66, 407)  # SFTP sidebar
    wait(0.4)
    snap("sftp-before-connect")
    click(1075, 405)  # Connect SFTP using the saved vault password
    wait(1.5)
    snap("sftp-connected")
    # Manual local path entry: type the absolute home/files folder and Enter.
    click(720, 130)
    chord("Control_L+a")
    type_text(str(files))
    chord("Return")
    wait(0.6)
    snap("sftp-local-path")
    # Drag upload.txt from the local pane to the remote pane (real DnD upload).
    drag(320, 228, 1060, 400)
    wait(1.2)
    assert (home / "remote" / "upload.txt").read_text() == "Upload test\n", "drag upload failed"
    # Manual remote relative path entry: "sub" resolves under current "/" and lists deep.txt.
    click(1278, 130)
    chord("Control_L+a")
    type_text("sub")
    chord("Return")
    wait(0.8)
    snap("sftp-remote-path")
    # Drag remote deep.txt back to the local files pane (real DnD download).
    drag(900, 228, 360, 500)
    wait(1.2)
    assert (files / "deep.txt").read_text() == "deep\n", "drag download failed"
    snap("sftp-transferred")
    # Conflict handling on drag upload: remote "/" now contains upload.txt.
    click(1278, 130)
    chord("Control_L+a")
    type_text("/")
    chord("Return")
    wait(0.6)
    (files / "upload.txt").write_text("replacement")
    # Local files now: deep.txt (y=348), upload.txt (y=374).
    drag(320, 265, 1060, 400)
    wait(0.5)
    snap("conflict")
    chord("Escape")
    wait(0.3)
    assert (home / "remote/upload.txt").read_text() == "Upload test\n"
    drag(320, 265, 1060, 400)
    wait(0.5)
    chord("Tab")
    chord("Tab")
    chord("Tab")
    chord("Return")
    wait(0.8)
    assert (home / "remote/upload.txt").read_text() == "replacement"
    snap("sftp")
    snap("sftp")
    resize(1000, 700)
    click(95, 550)  # Logs & diagnostics
    wait(0.7)
    snap("logs")
    click(488, 166)  # Diagnostic report tab
    wait(0.3)
    snap("report-tab")
    click(380, 330)  # Generate diagnostic report
    wait(0.6)
    snap("report")
    report = next((config / "logs").glob("diagnostic-*.txt")).read_text()
    assert (
        "daemon: pid=" in report
        and "temporary" not in report
        and "os-release" not in report
    )
    window().configure(width=1000, height=850)
    wait()
    click(90, 639)  # Shell profiles
    snap("shells")
    click(307, 421)  # Open tab on the "sh" shell card
    wait(0.8)
    assert any("/bin/sh" in row for row in sessions())
    window().configure(width=1000, height=700)
    wait()
    chord("Control_L+comma")
    snap("settings")
    chord("Escape")
    window().configure(width=670, height=490)
    wait()
    chord("cs+j")
    snap("narrow")
    chord("Escape")
    window().configure(width=1000, height=700)
    wait()
    chord("cs+F12")
    gui.wait(4)
    forwarding()
    launch()
    chord("cs+F6")
    snap("retained")
    forwarding()
    shutdown()
    launch()
    assert len(sessions()) == 1
    chord("cs+q")
    chord("Return")
    gui.wait(4)
    wait(0.4)
    assert not list(home.glob("xterm-rs-*/v1-*.sock"))
    print("SSH restart, tunnels, keys, SFTP, report, shell and exit passed")


def extra():
    click(90, 613)  # Backup & restore
    wait(0.3)
    click(383, 167)  # Create tab
    wait(0.3)
    window().configure(width=1000, height=900)
    wait()
    snap("create-tab")
    click(278, 394)  # Settings and shell profiles
    click(464, 394)  # Snippets
    click(548, 394)  # SSH hosts
    snap("create-form")
    click(327, 784)  # Create backup
    wait(0.8)
    archive = next((config / "backups").glob("*.xtbak"))
    old = json.loads((config / "snippets.json").read_text())
    assert json.loads(json.loads(archive.read_text())["payload"])["snippets"] == old
    click(305, 169)  # Local archives tab
    wait(0.5)
    snap("archive")
    click(360, 371)  # open archive in Restore
    wait(0.4)
    snap("backup")
    (config / "snippets.json").write_text("[]")
    click(588, 413)  # Verify and preview
    wait(0.8)
    snap("restore")
    click(465, 454)  # Snippets restore selection
    click(335, 563)  # Restore selected…
    wait(0.3)
    snap("restore-selected")
    chord("Tab")
    chord("Return")
    wait(0.6)
    assert json.loads((config / "snippets.json").read_text()) == old
    chord("Escape")
    for action, name in [
        ("cs+F4", "daemon"),
        ("cs+F5", "projects"),
        ("cs+F9", "containers"),
        ("Control_L+Alt_L+u", "updates"),
    ]:
        chord(action)
        snap(name)
        chord("Escape")
    chord("cs+F3")
    wait(0.3)
    click(291, 169)  # Runs tab
    wait(0.3)
    click(354, 334)  # Name
    type_text("fixture")
    click(820, 334)  # Command
    type_text("echo $$ > ~/jobpid && exec sleep 120")
    snap("tasks-filled")
    click(900, 374)  # Run in background
    wait(0.8)
    snap("tasks")
    assert (home / "jobpid").exists()
    chord("Escape")
    count = len(sessions())
    chord("cs+F2")
    wait(0.3)
    click(800, 341)  # New workspace name (already focused, click is explicit)
    type_text("lab")
    click(719, 386)  # Create
    wait(0.5)
    assert len(sessions()) == count + 1
    chord("cs+F2")
    snap("spaces")
    chord("Escape")
    wait(0.3)
    chord("cs+p")
    type_text("lab")
    snap("palette")
    chord("Escape")
    wait(0.3)
    chord("cs+s")
    wait(0.4)
    saved = json.loads((config / "session.json").read_text())
    assert len(saved["spaces"]) == 2 and saved["spaces"][0]["name"] == "lab"
    assert len(saved["tabs"]) == 2
    window().configure(width=1000, height=700)
    wait()


gui = server = None
rd, wr = os.pipe()
x = system_tool(
    "Xvfb",
    "-displayfd",
    str(wr),
    "-screen",
    "0",
    "1440x960x24",
    "-nolisten",
    "tcp",
    pass_fds=(wr,),
)
os.close(wr)
try:
    num = os.read(rd, 20).strip().decode()
    assert num.isdigit()
    os.environ["DISPLAY"] = ":" + num
    d = display.Display()
    root = d.screen().root
    server = sp.Popen(
        [sys.executable, pathlib.Path(__file__).with_name("fixture.py")],
        stdout=(out / "server.log").open("w"),
    )
    for _ in range(100):
        if (config / "ready").exists() or server.poll() is not None:
            break
        time.sleep(0.1)
    assert server.poll() is None and (config / "ready").exists()
    exercise()
finally:
    if gui and gui.poll() is None:
        if window():
            snap("failure")
        gui.terminate()
        gui.wait()
        sp.run([exe, "--stop-daemon"])
    if server:
        server.terminate()
        server.wait()
    x.terminate()
    x.wait()
