#!/usr/bin/env python3
"""Build a Debian .deb package from a staged filesystem root (no dpkg needed)."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import tarfile
from pathlib import Path


def collect_files(root: Path):
    entries = []
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        entries.append((rel, path))
    return entries


def add_tree(tar: tarfile.TarFile, root: Path, transform=None):
    added_dirs = set()
    for rel, path in collect_files(root):
        rel = transform(rel) if transform else rel
        parts = rel.strip("./").split("/")
        for i in range(1, len(parts)):
            d = "./" + "/".join(parts[:i]) + "/"
            if d not in added_dirs:
                info = tarfile.TarInfo(d)
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                info.uid = info.gid = 0
                info.uname = info.gname = "root"
                info.mtime = 0
                tar.addfile(info)
                added_dirs.add(d)
        if path.is_dir():
            d = "./" + rel.strip("./") + "/"
            if d not in added_dirs:
                info = tarfile.TarInfo(d)
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                info.uid = info.gid = 0
                info.uname = info.gname = "root"
                info.mtime = 0
                tar.addfile(info)
                added_dirs.add(d)
            continue
        data = path.read_bytes()
        info = tarfile.TarInfo("./" + rel.strip("./"))
        info.size = len(data)
        info.mode = 0o755 if path.stat().st_mode & 0o111 else 0o644
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        info.mtime = 0
        tar.addfile(info, io.BytesIO(data))


def make_tar_gz(root: Path, transform=None) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(fileobj=buf, mode="wb", mtime=0, filename="") as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as tar:
            add_tree(tar, root, transform)
    return buf.getvalue()


def build_control_tar(control: str, extra: dict[str, tuple[bytes, int]]) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(fileobj=buf, mode="wb", mtime=0, filename="") as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as tar:
            items = [("control", (control.encode(), 0o644))] + sorted(extra.items())
            for name, (data, mode) in items:
                info = tarfile.TarInfo("./" + name)
                info.size = len(data)
                info.mode = mode
                info.uid = info.gid = 0
                info.uname = info.gname = "root"
                info.mtime = 0
                tar.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def write_ar(path: Path, members: list[tuple[str, bytes]]):
    out = bytearray(b"!<arch>\n")
    for name, data in members:
        if len(name) + 1 > 16:
            raise ValueError(f"ar member name too long: {name}")
        header = (
            f"{name + '/':<16}"
            f"{0:<12}"
            f"{0:<6}"
            f"{0:<6}"
            f"{'100644':<8}"
            f"{len(data):<10}"
            "`\n"
        ).encode("ascii")
        assert len(header) == 60, len(header)
        out.extend(header)
        out.extend(data)
        if len(data) % 2:
            out.append(0x0A)
    path.write_bytes(bytes(out))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True, choices=["amd64", "arm64"])
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()

    root = args.root.resolve()
    files = [(rel, p) for rel, p in collect_files(root) if p.is_file()]
    installed_size = sum(p.stat().st_size for _, p in files)
    md5_lines = []
    for rel, p in files:
        digest = hashlib.md5(p.read_bytes()).hexdigest()
        md5_lines.append(f"{digest}  {rel.strip('./')}\n")
    control = f"""Package: 0xterm
Version: {args.version}
Architecture: {args.arch}
Maintainer: toxxxaka (AK) <iamantonyk@duck.com>
Installed-Size: {(installed_size + 1023) // 1024}
Depends: libc6 (>= 2.31), libgcc-s1
Conflicts: xterm
Recommends: libgl1, libegl1, xdg-utils, openssh-client
Section: utils
Priority: optional
Homepage: https://github.com/toxxxaka/0xTerm
Description: fast, modern terminal emulator with a detachable PTY daemon
 0xTerm is a GPU-accelerated terminal emulator written in Rust. A local
 daemon owns PTY sessions, background tasks, schedules and SSH tunnels so
 they keep running after the graphical window closes.
"""
    postinst = b"""#!/bin/sh
set -e
if [ "$1" = configure ]; then
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
  fi
fi
exit 0
"""
    postrm = b"""#!/bin/sh
set -e
if [ "$1" = remove ] || [ "$1" = purge ]; then
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
  fi
fi
exit 0
"""
    control_tar = build_control_tar(
        control,
        {
            "md5sums": ("".join(md5_lines).encode(), 0o644),
            "postinst": (postinst, 0o755),
            "postrm": (postrm, 0o755),
        },
    )
    data_tar = make_tar_gz(root)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    write_ar(
        args.output,
        [
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", control_tar),
            ("data.tar.gz", data_tar),
        ],
    )
    print(f"Built {args.output}")


if __name__ == "__main__":
    main()
