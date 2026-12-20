# 0xTerm v@VERSION@ — Quality, Reliability & Windows Performance Update

**Windows x64 pre-release.** Physical Windows 11 desktop testing is pending. Please check your display scaling, keyboard layout and full exit behavior before relying on this build. No Windows speedup has been measured.

- Terminal keyboard input is isolated from toolbar focus. Terminal zoom and application scaling have separate settings.
- Snippets open in literal mode by default. Parameter expansion requires explicit declarations. Review older templates before running them.
- Hosts, Keychain, Port Forwarding, shell profiles and diagnostics have dedicated controls. Saved SSH password lookup and askpass handling have been repaired.
- Choose whether closing the window leaves sessions running. Full exit stops the shared daemon and its sessions.
- Background command probes avoid opening Windows console windows. Both packages include OpenSSH client tools.

Use the offline per-user installer or extract the entire portable ZIP and open 0xTerm.exe. Back up your profile before upgrading. Compare the download with SHA256SUMS.txt.

Known gaps include partial English and Russian localization, limited live container coverage and pending physical Windows validation of display, IME and process lifecycle behavior.
