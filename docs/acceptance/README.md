# 0xTerm 1.0.7 local acceptance record

**PENDING OWNER ACCEPTANCE** · Linux x86-64 development build · December 19, 2026

This is a partial delivery. Status applies only to the workflow described on each row. The screenshots use disposable fixture data. Owner screenshot numbers refer to the written observations. The original images were unavailable.

## Launch and reproduce

From the repository root, the development launch command is

```sh
CARGO_TARGET_DIR=/data/Projects/.cargo-target/0xTerm cargo run --offline -p xterm --bin xterm
```

Normal launch reads the current user's data. For tests I used a private configuration and X server. The mount was /data on /dev/sda9 and target resolved to /data/Projects/.cargo-target/0xTerm. No package or version change is needed.

```sh
set -e
export CARGO_TARGET_DIR=/data/Projects/.cargo-target/0xTerm
test "$(readlink -f target)" = "$CARGO_TARGET_DIR"
test "$(findmnt -n -o TARGET -T target)" = /data
cargo build --offline --workspace
(
    root=$(mktemp -d "$CARGO_TARGET_DIR/tests.XXXXXXXX")
    export XDG_CONFIG_HOME="$root" XDG_RUNTIME_DIR="$root" XDG_STATE_HOME="$root"
    cargo test --offline --workspace -- --test-threads=1
)
export PYTHONPATH="$PWD/target/qa-python"
python3 scripts/gui/accept.py
python3 scripts/gui/accept.py --management
```

The Python harness needs python-xlib, Pillow, AsyncSSH, Xvfb, xclip, setxkbmap, Bash, Python 3 and OpenSSH. The Python dependencies for this run are under target/qa-python. Run the two modes sequentially with loopback ports 24311–24315 free. Each creates its own HOME, XDG paths, temporary working directory and X display. XTest injects real input at the tested 1000 × 700 geometry. The harness depends on the available fonts, shell list and English layout. Raw fixture directories under target/gui-* contain test-only credentials and private keys. Only screenshots are included here.

## Defect and acceptance matrix

Paths below are relative to src unless explicitly prefixed. GUI evidence comes from [accept.py](../../scripts/gui/accept.py) and [fixture.py](../../scripts/gui/fixture.py). A page opening counts as navigation evidence only.

| Owner issue | Status | Diagnosis, change and evidence | Remaining limits |
|---|---|---|---|
| Enter and Escape, screenshot 1 | VERIFIED BY GUI TEST | Close buttons lacked reliable default focus. egui also reserved quit shortcuts. app.rs now manages focus, default activation, return suppression and restoration. [Close](screenshots/confirm.png) passed Escape, Tab then Enter to cancel, Enter to confirm and Space on pane close. Actual session counts changed as expected. | Shift+Tab, repeat timing and assistive technology need broader coverage. |
| Destructive and edit dialogs | IMPLEMENTED | Shared confirmation in app.rs, app/{connections,management,ops,containers_ui,backup_ui,sftp}.rs. Cancel is the safe default for destructive data changes. [SFTP conflict](screenshots/conflict.png) and [restore](screenshots/restore.png) were exercised. Text editing retains widget ownership. | Some prompts still use dedicated inline confirmation. All deletion, import, editing, authentication and error paths have not had native tests. Bulk tab close still takes immediate effect. |
| Unexpected variables, screenshot 2 | VERIFIED BY GUI TEST | snippets.rs previously inferred variables from script syntax. Old and new snippets default to literal. app/ops.rs, app/palette.rs and pane.rs separate [Copy](screenshots/snippets.png), [Insert](screenshots/insert.png) and [Run](screenshots/run.png). xclip matched the literal Unicode Docker command. Insert created no marker until Return. Run created it only after confirmation. | Clipboard and PTY tests use representative scripts. Unsupported control sequences and unsafe multiline insertion without bracketed paste return an error. |
| Explicit expansion | VERIFIED BY GUI TEST | [Parameter preview](screenshots/parameters.png) produced the expected clipboard value. Rust tests cover empty input, templates, nested braces, JSON, YAML, ANSI, PowerShell, shell syntax, heredoc, Unicode, missing values and escaping. | Full script corpus has parser coverage only. Expanded Run and Insert need separate native cases. |
| Typing opens settings, screenshot 3 | REPRODUCED | Plain cat /etc/os-release did not reproduce on demand. Tab followed by Enter did open Settings when egui moved focus to navigation. Ctrl+Shift+Q could exit the GUI. A slash-specific cause was not established. | Owner's exact original event sequence remains unknown. |
| Terminal routing | VERIFIED BY GUI TEST | app.rs, input.rs, pane.rs isolate shell input before chrome and disable framework quit shortcuts. [Typing](screenshots/typing.png) included paths, pipes, braces, substitutions, commented grep/SSH/Docker lines, 640 seeded random characters, Alt+Shift English/Russian switching, paste, and raw PTY bytes 3, 4, 26, 18 for Ctrl+C/D/Z/R. No unexpected Settings dispatch. SSH also received interactive input. Diagnostics use action and modifier state. | No exhaustive native scan-code trace, Wayland, Alt+Tab window manager, Windows AltGr or long-duration soak. Existing binding migration and stale modifier tests ran. |
| Zoom | VERIFIED BY GUI TEST | egui also handled zoom globally. app.rs disables it. pane.rs, render.rs, session.rs and app/chrome.rs separate font, family, line height, tab zoom, UI scale and native DPI. [Zoom](screenshots/zoom.png) changed stty rows × columns from 35 × 87 to 33 × 82 and Ctrl+0 restored them. Sidebar crop identical. | Minus, accessibility scaling and mixed-DPI displays lack equivalent native evidence. |
| Hosts, screenshot 4 | VERIFIED BY GUI TEST | The editor was also the browser. app/connections.rs now separates [cards/list](screenshots/hosts.png) and [editor](screenshots/editor.png), supports search, folders, tags, favorites, recent sorting, context actions, splits and relevant auth fields. Created, renamed, saved and connected a loopback host. | No bulk selection or configurable OS icons/colors. Not every context action tested. |
| Password ignored | VERIFIED BY GUI TEST | The form mixed key and password fields. vault.rs lost namespaced IDs by splitting at the first colon. main.rs expected a helper subcommand that OpenSSH never supplies. ssh.rs now handles actual prompts, uses a vault ID, restricts fallback and adds [server verification](screenshots/trust.png). Blank edit preserved the password. Server accepted login [before](screenshots/ssh.png) and [after restart](screenshots/restart.png). No password in host JSON. | Verify a new key independently before trusting it. ProxyJump disables automatic helper use. MFA, agents, encrypted key login and bundled Windows OpenSSH pending. Previously overwritten entries cannot be reconstructed. |
| Keys, screenshot 6 | VERIFIED BY GUI TEST | The tool body existed but missed the dispatch gate. app/{tools,ops}.rs, sshkeys.rs now expose [Keychain](screenshots/keychain.png), generate Ed25519 or RSA, validate references, accept pasted OpenSSH keys, show fingerprints and support controlled exports. Generated Ed25519, [imported public file](screenshots/import.png), matched fingerprints and [deployed](screenshots/deployment.png). | AsyncSSH accepted the extracted authorized key and handled real public-key authentication. It emulated the remote install command. RSA, clipboard import, encrypted keys and export need more tests. No native file picker, passphrase change or full metadata sorting. |
| Port Forwarding | VERIFIED BY GUI TEST | Same dispatch defect. app/ops.rs, tunnels.rs provide typed forms, previews, groups, startup option, reconnect polling and stable task association. Started three seeded rules via [group](screenshots/tunnels.png). Each passed 256 random bytes through its actual SSH channel, including SOCKS5 negotiation, on other pages, detached and [reattached](screenshots/retained.png). | Creation, restart, conflict handling and forced reconnect need native coverage. Retry logic runs while GUI is alive. Running process alone does not establish tunnel readiness. |
| Diagnostics | VERIFIED BY GUI TEST | Same dispatch defect plus incomplete detail parsing. app/ops.rs, logging.rs and crates/core/src/platform.rs show [records](screenshots/logs.png), live refresh, filters, selected copy/export, optional activity retention and [report](screenshots/report.png). Export included daemon state and excluded fixture password and typed path. | Unified sources with component filters. Dedicated crash browser, opening individual files, multi-select, configurable system rotation and full retention controls incomplete. |
| Wrong destinations | ROOT CAUSE IDENTIFIED | app.rs and app/tools.rs had separate action allowlists. The generic input branch is now limited to rename, label, prompt and palette. app/chrome.rs routes Containers to its manager and exposes SFTP and backups. See inventory below. | Source coverage of actions exceeds end-to-end coverage. |
| Shells, final screenshot | VERIFIED BY GUI TEST | Static platform list replaced by availability checks and quick menu. profile.rs, exec.rs, app/profiles.rs and pane.rs provide [profiles](screenshots/shells.png), default, recent, custom executable, args, environment, cwd, login, interactive and splits. Bash and sh ran as PTYs. | Windows distribution-specific discovery, custom icon/color, picker, test button and all installed shells unverified or incomplete. |
| Workspace design and framework | IMPLEMENTED | Retained egui/eframe and the terminal core. Explicit page routing, scroll containers, resizable navigation, terminal tool panels, graphite surfaces, focus outline, [settings](screenshots/settings.png) and [670 × 490 layout](screenshots/narrow.png). English and Russian navigation and primary headings. | Translation remains partial in both directions. Narrow layouts may scroll horizontally. Light/system, screen readers, multiple panels and monitors need acceptance. |
| Exit leaves processes | VERIFIED BY GUI TEST | Previous close could detach a persistent daemon. app.rs, crates/{core,daemon}/src/lib.rs and app/management.rs provide [exit choices](screenshots/exit.png), settings, explicit stop and conditional idle exit. Linux tests checked session PIDs, socket removal, retained tunnels, active background job termination and last-pane closure. | The original Windows process identity is unknown. Complete exit stops all sessions of this daemon, including other attached windows. |
| Windows 11 | BLOCKED | No Windows runtime available. Existing Job Object and ConPTY cleanup was reviewed. Shared close policy changed. | No verified Windows-specific fix. Process tree, helper cleanup, active transfers, OS shutdown, upgrade, DPI and DPAPI require Windows testing. |
| SFTP | VERIFIED BY GUI TEST | app/sftp.rs and sftpnet.rs fixed lost worker state, missing subsystem request and reversed download paths. [Listing](screenshots/listing.png), [upload/download](screenshots/sftp.png), byte comparisons, Escape preserving old file and confirmed replacement passed. Transfers use staged files. | Separate native first-use trust store. Explicit verification also pins its fingerprint. Native ProxyJump refused. Recursive, cancellation during transfer, interruption recovery and Windows paths need tests. |
| Containers | BLOCKED | [Engine detection](screenshots/containers.png) correctly reported both engines missing. app/containers_ui.rs routes to inventory and confirms removal. | No Docker or Podman runtime accessible. No owner containers touched. |
| Backup, tasks, sessions | VERIFIED BY GUI TEST | [Backup](screenshots/backup.png) saved snippets, then restored them after clearing the fixture. [Tasks](screenshots/tasks.png) ran a real sleep job and complete exit removed its PID. [Workspaces](screenshots/spaces.png) created a second shell. app/palette.rs now parks the previous workspace when switching. | Encrypted archive regression uses Rust tests. Restore is atomic per file, not transactional across files. Restart after restore. |
| Other v1.0.7 features | VERIFIED LOCALLY | Rust tests cover layout, tabs, fuzzy search, broadcast targeting, project validation, task scheduling, command parsing, update metadata and migration. [Projects](screenshots/projects.png), [daemon](screenshots/daemon.png) and [updates](screenshots/updates.png) were inspected. | Full live Command Blocks, broadcast, project execution, activity, performance modes and update service matrix outstanding. No remote update action requested. |
| Daemon race | VERIFIED LOCALLY | ipc.rs removed a recovery path that unlinked a held lock. Only the daemon with the kernel lock cleans stale endpoints. crates/daemon/tests/lifecycle.rs exercised concurrent starters, preserved inode, killed owner, stale socket recovery and conditional shutdown. | Windows transport and multi-user isolation need native review. |
| Backup and vault | VERIFIED LOCALLY | backup.rs, app/backup_ui.rs, vault.rs preserve the stored KDF count. A synthetic 200,000-iteration legacy archive and current 600,000-iteration roundtrip passed. Added preflight validation, background creation/preview and protection for manual archives during automatic retention. | No historical owner archive used. Vault and application configuration remain accessible to the same OS account. |
| Performance | VERIFIED LOCALLY | Linux debug measurements below. Hidden page bodies are skipped and logs are bounded. | No broad large-collection virtualization, GPU, battery or Windows benchmarks. Some synchronous filesystem and IPC work remains. |
| Acceptance and delivery | PENDING OWNER ACCEPTANCE | Tests, screenshots, action inventory and limitations are local. | Partial scope. No release authorization implied. |

## Action inventory

The registry lives in src/workspace.rs. Sidebar, toolbar, menus, key bindings and palette actions converge on TerminalApp::execute in src/app.rs. The table maps all enum variants by destination. It is a routing inventory, not a claim that every control has passed native testing.

| Actions | Destination and operation |
|---|---|
| Projects, Spaces | Project JSON and trust preview in app/projects.rs, workspace creation and transfer in app/spaces.rs |
| Settings, Sidebar, Scheme | Preferences page and navigation toggle in app/chrome.rs, terminal theme picker in app/tools.rs |
| Find, Blocks, Custom | Search bar, Command Blocks and resizable snippet panel |
| Tasks, Daemon, Detach | Background runs and schedules, daemon dashboard and explicit window detachment |
| Ssh, Keys, Tunnels, Sftp | Host browser and editor, Keychain, forwarding rules and native dual-pane transfer queue |
| Containers, Isolate | Engine inventory and dedicated isolated environment creator |
| Save, Forget | Write the session layout or confirm deleting its saved snapshot |
| Profiles, New, Right, Down | Shell manager, default tab and pane splits |
| Next, Prev, Focus | Navigate live tabs and panes |
| Rename, Label, Prompt | Edit tab title, pane name or prompt |
| Broadcast, Copy, Paste | Recipient selection, terminal selection copy and paste policy |
| Close, CloseTab | Confirm and terminate the selected pane or tab |
| Duplicate, PinTab, TabColor, Reopen | Clone layout, pin, apply accent or restore closed layout |
| CloseOthers, CloseLeft, CloseRight | Close eligible unpinned tabs by range |
| Palette | Fuzzy action, tab, host, snippet, workspace and shell selection. [Native switch](screenshots/palette.png) preserved two workspaces in session.json. |
| Logs, Backup, Update | Diagnostic viewer and export, archive preview and restore, notification-only version check |

## Operating notes and security

- Existing snippet content stays literal. For expansion enable parameterization and declare each name, default, optional flag and description. Write `@{name}` to insert a value and `@@{name}` to keep a literal placeholder. Expansion is single pass. Values are raw text. Check quoting and the preview before executing. Run targets the pane that initiated the operation.
- Choose Password explicitly. For a new host, compare **Verify host key** with an independently obtained fingerprint. Empty edits retain saved credentials. Use the removal checkbox to forget one. Identity selection and agent login are separate. Avoid secrets in startup commands, environment settings, snippets and notes. Plain configuration backups may contain these fields.
- Windows retains per-user DPAPI. New Unix vault entries use authenticated encryption with a 0600 key in the same configuration directory. This does not isolate credentials from software running as that user. Legacy Unix entries remain readable and are not bulk rewritten. Generated private keys require an optional passphrase for encryption. References retain their original file permissions. Removing an identity keeps its files.
- SSH helper environment contains a vault reference. Host confirmation prompts are refused by that helper. Native SFTP has separate trust-on-first-use behavior for unpinned destinations. Bundled Windows SSH binary validation, signed update verification, adversarial IPC tests and exhaustive diagnostic redaction checks remain outstanding. Review local exports before sharing.
- SFTP v3 overwrite stages the incoming file and renames the original until replacement succeeds. A disconnect during rename can leave temporary files for recovery. Local non-overwrite downloads require hard-link support. The fixture used a Linux filesystem.
- The GUI uses the existing Rust renderer with dedicated workspace routing. A toolkit migration would also require replacing terminal integration, accessibility and platform event handling. The implementation retains those paths and addresses observed focus and routing defects directly. Workflow references included [Termius host and identity management](https://www.termius.com/free-ssh-client-for-windows), [Windows Terminal panes](https://learn.microsoft.com/en-us/windows/terminal/panes), [Tabby](https://tabby.sh/), [Warp launch configurations](https://docs.warp.dev/terminal/sessions/launch-configurations/) and [WezTerm launch menus](https://wezterm.org/config/lua/config/launch_menu.html).

## Measurements

Three alternating launches of an existing local 1.0.7 development binary and the changed debug build on Xvfb with software rendering. Measurements used the first mapped window, then a shell-created marker file, a two-second idle CPU sample and GUI RSS from /proc. These small samples are descriptive. Variance exceeds the apparent startup improvement. They exclude daemon memory.

| Median | Prior binary | Changed build |
|---|---:|---:|
| Window mapped | 304 ms | 286 ms |
| Shell marker | 438 ms | 414 ms |
| Idle GUI CPU | 0.0% | 0.0% |
| GUI RSS | 137,052 KiB | 140,396 KiB |

The changed build used about 3.3 MiB more GUI RSS. Individual window times were 590, 304, 304 ms and 274, 315, 286 ms. Shell times were 724, 431, 438 ms and 403, 445, 414 ms. The debug build emitted a future compatibility warning for russh 0.54.5.

The regular offline workspace suite passed 106 tests. The one ignored manual probe was run separately after fixing disposal of unused headless texture updates in src/perf.rs. It passed with median and p95 PTY echo of 71 and 85 microseconds, 50,000 lines in 830 ms with the final marker intact, and median cached frame times of 0.18, 0.54 and 1.43 ms for empty, short and dense rows. This measures a headless debug workload. It excludes GPU presentation latency.

## Owner checks

1. Try shell completion, ordinary paths, layout changes, repeated keys, custom shortcuts and close confirmations.
2. Copy, insert and run a harmless template. Inspect parameter expansion, multiline paste and the target session.
3. Review terminal zoom, light and system themes, language, host editing and narrow windows on each display.
4. Use a disposable SSH host with a verified fingerprint. Check both password and encrypted identity login after restart, SFTP conflicts, tunnel reconnect and key deployment.
5. On Windows compare process trees after detach, full exit and the last tab. Exercise active transfers, tasks and container engines in a disposable environment. Confirm external containers survive.
