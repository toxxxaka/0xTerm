"""Run from repository root with python-xlib, Pillow, asyncssh, Xvfb, setxkbmap and xclip.
Use --management for the backup, task and workspace scenarios.
Uses a new X server, HOME, shell cwd, daemon, host key and loopback SSH server.
Never inject input into the developer's desktop. Evidence stays in target/.
"""

import os, subprocess as sp, tempfile, shutil, socket, time, json, pathlib, sys
from Xlib import X, XK, display
from Xlib.ext import xtest
from PIL import Image

exe = pathlib.Path("target/debug/xterm").resolve()
assert exe.is_file()
out = pathlib.Path(tempfile.mkdtemp(prefix="gui-", dir="target")).resolve()
print("Evidence", out, flush=True)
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
    click(583, 373)
    gui.wait(4)
    wait(0.5)
    assert not list(home.glob("xterm-rs-*/v1-*.sock"))
    assert not any(pathlib.Path(f"/proc/{pid}").exists() for pid in pids)


def clipboard():
    p = system_tool("xclip", "-sel", "clip", "-o", stdout=sp.PIPE)
    return p.communicate(timeout=2)[0].decode()


def forwarding():
    for port in [24313, 24314, 24315]:
        with socket.create_connection(("127.0.0.1", port), 3) as s:
            if port == 24315:
                s.sendall(b"\x05\x01\x00")
                assert s.recv(2) == b"\x05\x00"
                s.sendall(b"\x05\x01\x00\x01\x7f\x00\x00\x01" + (24312).to_bytes(2))
                assert s.recv(10, socket.MSG_WAITALL)[1] == 0
            b = os.urandom(256)
            s.sendall(b)
            assert s.recv(256, socket.MSG_WAITALL) == b
            print(port, "passed", flush=True)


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
    (config / "preferences.json").write_text(
        json.dumps(dict(updates=dict(auto=False), appearance=dict(english=True)))
    )
    trusted = (config / "known_hosts").read_bytes()
    (config / "known_hosts").unlink()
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
    click(706, 165)
    assert clipboard() == literal
    click(761, 165)
    snap("insert")
    assert not (home / "marker").exists()
    click(310, 279)
    chord("Return")
    assert (home / "marker").read_text() == "Привет {{.Name}} ${PATH}\n"
    (home / "marker").unlink()
    click(813, 165)
    snap("run")
    assert not (home / "marker").exists()
    click(388, 389)
    assert (home / "marker").read_text() == "Привет {{.Name}} ${PATH}\n"
    click(709, 233)
    snap("parameters")
    chord("Return")
    assert clipboard() == "echo ok"
    click(842, 54)
    print("keyboard, zoom and snippets passed", flush=True)
    chord("cs+j")
    click(263, 117)
    click(440, 145)
    type_text("lab")
    chord("Tab")
    type_text("127.0.0.1")
    chord("Tab")
    type_text("tester")
    click(413, 252)
    chord("Control_L+a")
    type_text("24311")
    chord("Return")
    click(450, 278)
    click(467, 360)
    click(457, 305)
    type_text("temporary")
    click(255, 505)
    click(780, 506)
    wait(0.6)
    snap("trust")
    chord("Tab")
    chord("Return")
    assert trusted.split()[2] in (config / "known_hosts").read_bytes()
    click(445, 144)
    chord("Control_L+a")
    type_text("lab edited")
    click(256, 505)
    snap("editor")
    host = json.loads((config / "ssh.json").read_text())[0]
    assert (
        host["name"] == "lab edited"
        and host["auth"] == "password"
        and "temporary" not in str(host)
    )
    click(355, 506)
    wait(0.8)
    snap("ssh")
    assert "auth True" in (out / "server.log").read_text()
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
                    listen=24313 + i,
                    dest_host="127.0.0.1",
                    dest_port=24312,
                    group="Lab",
                )
                for i, name in enumerate(("local", "remote", "socks"))
            ]
        )
    )
    launch()
    chord("cs+j")
    snap("hosts")
    click(267, 249)
    wait(0.7)
    assert (out / "server.log").read_text().count("auth True") >= 2
    type_text("cat /etc/os-release")
    chord("Return")
    snap("restart")
    chord("cs+F6")
    click(312, 245)
    wait(1)
    snap("tunnels")
    forwarding()
    click(75, 330)
    click(681, 161)
    type_text("demo")
    click(750, 267)
    wait(0.7)
    rec = json.loads((config / "keys.json").read_text())[0]
    assert rec["key_type"] == "ED25519"
    click(265, 166)
    snap("keychain")
    click(620, 421)
    wait(1)
    snap("deployment")
    assert (
        pathlib.Path(rec["public_path"]).read_text().strip()
        == (home / "remote/authorized_keys").read_text().strip()
    )
    assert "public key verification" in (out / "server.log").read_text()
    click(693, 160)
    chord("Control_L+a")
    type_text("public")
    click(710, 186)
    chord("Control_L+a")
    type_text(rec["public_path"])
    click(603, 267)
    snap("import")
    imported = json.loads((config / "keys.json").read_text())[1]
    assert (
        not imported["private_path"] and imported["fingerprint"] == rec["fingerprint"]
    )
    forwarding()
    click(66, 570)
    click(589, 116)
    wait(1)
    snap("listing")
    click(655, 245)
    click(737, 167)
    wait(0.7)
    click(265, 240)
    click(286, 188)
    wait(0.8)
    snap("sftp")
    for f in ["fixture.txt", "upload.txt"]:
        assert (files / f).read_bytes() == (home / "remote" / f).read_bytes()
    (files / "upload.txt").write_text("replacement")
    click(286, 188)
    snap("conflict")
    chord("Escape")
    assert (home / "remote/upload.txt").read_text() == "Upload test\n"
    click(286, 188)
    chord("Tab")
    chord("Tab")
    chord("Tab")
    chord("Return")
    wait()
    assert (home / "remote/upload.txt").read_text() == "replacement"
    click(66, 505)
    wait(0.7)
    snap("logs")
    click(449, 116)
    click(311, 188)
    snap("report")
    report = next((config / "logs").glob("diagnostic-*.txt")).read_text()
    assert (
        "daemon: pid=" in report
        and "temporary" not in report
        and "os-release" not in report
    )
    click(68, 639)
    snap("shells")
    click(254, 301)
    assert any("/bin/sh" in row for row in sessions())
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
    click(68, 605)
    click(403, 278)
    click(270, 402)
    wait()
    archive = next((config / "backups").glob("*.xtbak"))
    old = json.loads((config / "snippets.json").read_text())
    assert json.loads(json.loads(archive.read_text())["payload"])["snippets"] == old
    click(358, 485)
    type_text(str(archive))
    click(619, 509)
    wait()
    snap("backup")
    (config / "snippets.json").write_text("[]")
    click(405, 537)
    click(270, 586)
    snap("restore")
    chord("Tab")
    chord("Return")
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
    click(418, 158)
    type_text("fixture")
    click(392, 212)
    type_text("echo $$ > ~/jobpid && exec sleep 120")
    click(270, 238)
    wait()
    snap("tasks")
    assert (home / "jobpid").exists()
    chord("Escape")
    count = len(sessions())
    chord("cs+F2")
    type_text("lab")
    click(256, 176)
    wait()
    assert len(sessions()) == count + 1
    chord("cs+F2")
    snap("spaces")
    click(246, 135)
    chord("cs+p")
    type_text("workspace lab")
    snap("palette")
    chord("Return")
    chord("cs+s")
    saved = json.loads((config / "session.json").read_text())
    assert len(saved["spaces"]) == 2 and saved["spaces"][0]["name"] == "lab"
    assert len(saved["tabs"]) == 2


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
