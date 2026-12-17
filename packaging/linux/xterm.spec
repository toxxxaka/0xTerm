# Binary RPM spec for 0xTerm. Built by scripts/package-linux.sh.
%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

Name:           0xterm
Version:        %{xterm_version}
Release:        1%{?dist}
Summary:        A fast, modern terminal emulator with a detachable PTY daemon
License:        LicenseRef-xTerm-Non-Commercial-1.0
URL:            https://github.com/toxxxaka/0xTerm
BuildArch:      %{_target_cpu}
AutoReqProv:    no

Requires:       libc.so.6()(64bit)
Requires:       libgcc_s.so.1()(64bit)
Conflicts:      xterm
Recommends:     libgl1
Recommends:     libegl1
Recommends:     xdg-utils
Recommends:     openssh-clients

%description
0xTerm is a GPU-accelerated terminal emulator written in Rust. A local daemon
owns PTY sessions, background tasks, schedules and SSH tunnels so they keep
running after the graphical window closes.

%prep
# Binary-only package: files are staged before rpmbuild.

%build
# Prebuilt binaries are supplied via the staged root directory.

%install
mkdir -p %{buildroot}
cp -a %{xterm_stage}/. %{buildroot}/
find %{buildroot} -type d -exec chmod 0755 {} +

%files
/usr/bin/xterm
/usr/bin/xtermd
/usr/share/applications/0xterm.desktop
/usr/share/icons/hicolor
/usr/share/metainfo/tech.0x870x4k3r.xterm.metainfo.xml
%license /usr/share/doc/0xterm/LICENSE
%doc /usr/share/doc/0xterm/README.md
%doc /usr/share/doc/0xterm/copyright

%changelog
* Thu Dec 17 2026 toxxxaka (AK) <iamantonyk@duck.com> - %{xterm_version}-1
- Initial cross-platform release
