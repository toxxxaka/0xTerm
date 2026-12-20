import asyncssh as ssh, asyncio, os, pathlib

base = pathlib.Path(os.environ["XDG_CONFIG_HOME"]) / "xterm-rs"
remote = base.parent / "remote"
remote.mkdir(exist_ok=True)
(remote / "fixture.txt").write_text("sftp test")


class Test(ssh.SSHServer):
    def begin_auth(self, user):
        return True

    def password_auth_supported(self):
        return True

    def validate_password(self, user, pwd):
        ok = user == "tester" and pwd == "temporary"
        print("auth", ok, flush=True)
        return ok

    def public_key_auth_supported(self):
        return True

    def validate_public_key(self, user, key):
        print("public key verification", flush=True)
        return (
            remote / "authorized_keys"
        ).exists() and key.export_public_key().split()[1] in (
            remote / "authorized_keys"
        ).read_bytes()

    def connection_requested(self, host, port, *a):
        return host == "127.0.0.1" and port == 24312

    def server_requested(self, host, port):
        return host == "127.0.0.1" and port == 24314


async def shell(p):
    if p.command:
        if "authorized_keys" in p.command:
            import re

            m = re.search(r"line='(ssh-[^']+)'", p.command)
            if m:
                (remote / "authorized_keys").write_text(m[1])
        p.exit(0)
        return
    p.stdout.write("Authenticated · isolated SSH fixture\n")
    async for line in p.stdin:
        p.stdout.write("Received " + line)


async def echo(r, w):
    while b := await r.read(4096):
        w.write(b)
    w.close()


async def main():
    key = ssh.generate_private_key("ssh-ed25519")
    (base / "known_hosts").write_bytes(b"[127.0.0.1]:24311 " + key.export_public_key())
    await asyncio.start_server(echo, "127.0.0.1", 24312)
    await ssh.create_server(
        Test,
        "127.0.0.1",
        24311,
        server_host_keys=[key],
        process_factory=shell,
        sftp_factory=lambda c: ssh.SFTPServer(c, chroot=str(remote)),
    )
    (base / "ready").touch()
    await asyncio.Future()


asyncio.run(main())
