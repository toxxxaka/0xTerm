# 0xTerm secure updater (v1.0.8 candidate, release target v1.0.9)

## Architecture

1. **Discovery** (`src/updates.rs`): official GitHub Releases API
   `https://api.github.com/repos/toxxxaka/0xTerm/releases?per_page=30`.
   Stable excludes pre-releases; Preview accepts both. SemVer comparison
   handles pre-releases (`1.0.0-rc.2 < 1.0.0`, numeric identifiers) and
   never downgrades or accepts a version <= installed.
2. **Signed manifest**: each eligible release must carry an asset named
   `0xTerm-v<VERSION>-windows-x64-update.json` (Linux convention:
   `...-linux-x86_64-update.json`). The application embeds only the Ed25519
   public key `UPDATE_PUBLIC_KEY_HEX` in `src/updates.rs`; the private key is
   kept outside the repository. The signature covers canonical compact JSON
   of the fixed field order: `schema, version, channel, platform, arch,
   package_type, filename, size, sha256, release_id, release_url,
   published_at, notes, min_version`. Any missing/malformed/invalid signature
   fails closed — there is no checksum-only fallback.
3. **Binding checks**: platform/arch (`x86_64`), package type
   (`windows-inno-installer`), release id equal to GitHub release id, version
   matches tag, channel matches, min_version <= installed, safe single
   filename (no traversal/separators), HTTPS URL under
   `https://github.com/toxxxaka/0xTerm/releases/download/`, final redirects
   restricted to GitHub/objects.githubusercontent.com.
4. **Download** (`updates::spawn_download`): background thread, restricted
   staging directory `<config>/updates/staging/<version>/` (0700), symlink
   rejection, `create_new` file (0600), exact-size limit, live SHA-256,
   progress/speed events, cancellation flag removes partial file, retry
   button, size/hash re-verified by `verify_staged_file`.
5. **Installation** (`src/update_helper.rs`, binary `xterm-update-helper`):
   detached helper receives a single plan-file path (`pending-install.json`,
   absolute fields, 0600). It waits for the GUI PID to exit (90 s), copies
   `0xTerm.exe`, `xterm.exe`, `xtermd.exe` into a rollback directory,
   re-verifies installer size/SHA-256, runs the Inno Setup installer with an
   argv array (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS
   /RESTARTAPPLICATIONS=no /LOG=... /DIR=<existing install dir>`), verifies
   `xterm.exe --version` contains the expected version, restores previous
   binaries on installer/health failure, and restarts only after success.
   Result JSON is written to `<config>/updates/last-result.json` and shown in
   Update history on the next launch.
6. **GUI flow** (`src/app/updates_ui.rs`): installed build, last checked,
   channel, auto-check, explicit opt-in auto-download, explicit opt-in
   install-on-exit (closes sessions and stops daemon on exit), Check now,
   signed release card with release notes/id/package size, progress bar,
   speed, cancel, retry, signature/size/SHA-256 verification status, Install
   and restart / Install now with confirmation listing pane count, Install on
   exit / cancel queue, update history and rollback note.
   Portable mode (`portable.txt` or missing `unins000.exe` on Windows, or
   `XTERM_PORTABLE`) disables automatic installation. Linux builds can
   download/verify signatures but automatic installation is Windows-only.
7. **Daemon coordination**: installation stops live broadcast, sends
   `Request::Stop` to the daemon (ends panes, tasks, tunnels), then launches
   the helper and closes the GUI. Settings/keys/hosts/snippets/themes/
   workspaces are in the per-user config/vault, not the install directory, so
   they are preserved by the installer. `--dir` keeps the previous install
   location and per-user `PrivilegesRequired=lowest` keeps non-admin installs.

## Signing and release preparation

- Production private key (generated locally, **not in repo**):
  `/data/Projects/0xTerm-preview/update-signing/update-signing-key.pem`
  (0600, directory 0700). Public key hex:
  `08a91b00c4ab19b06260121cda1cac67949e08cdcacaccad61ef918b33f0ec73`.
- Sign manually:
  ```sh
  python3 scripts/make-update-manifest.py --version 1.0.9 --channel stable \
    --platform windows --arch x86_64 --package-type windows-inno-installer \
    --artifact dist/0xTerm-v1.0.9-windows-x64-setup.exe \
    --release-id <github_release_id> \
    --release-url https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.9 \
    --out dist/0xTerm-v1.0.9-windows-x64-update.json
  python3 scripts/sign-update-manifest.py \
    --key /path/to/update-signing-key.pem \
    --in dist/0xTerm-v1.0.9-windows-x64-update.json \
    --out dist/0xTerm-v1.0.9-windows-x64-update.json
  /data/Projects/.cargo-target/0xTerm/debug/xterm \
    --verify-update-manifest dist/0xTerm-v1.0.9-windows-x64-update.json
  ```
- `scripts/sign-update-manifest.py` requires `python3-cryptography`.
- Protected CI procedure: `.github/workflows/release.yml` publish job now
  creates the release, reads its id/publishedAt/url, builds the manifest with
  `make-update-manifest.py`, writes `secrets.UPDATE_SIGNING_KEY` to a 0600
  temp file with `umask 077`, signs, uploads the manifest asset and compares
  the downloaded asset byte-for-byte. The workflow fails if the secret is
  missing. The secret must be configured as an environment/repository secret;
  never commit it. The public key embedded in the application must match the
  secret key (rotate via a new app release if changed).
- Packaging: `scripts/package-windows.ps1` stages
  `xterm-update-helper.exe`; `packaging/windows/0xterm.iss.in` installs it
  into `{app}`. `Cargo.toml` defines the helper binary target.
- **Authenticode**: not yet implemented/verified; no code-signing certificate
  was available. The signature verified by the app is the Ed25519 signed
  update manifest, which is distinct from a Windows Authenticode signature.
  Add optional Authenticode thumbprint verification in the helper when a
  certificate is provisioned (documented pending item).

## Tests executed on Linux

- `cargo test -p xterm updates::tests`: 7 tests pass (positive/negative
  Ed25519 verification, wrong key, malformed signature, field binding
  rejection, URL policy/filenames, SemVer ordering, staging SHA-256).
- Production-key fixture: `xterm --verify-update-manifest signed.json` ok;
  tampered manifest rejected with exit 1.
- `scripts/test-updater-linux.sh` (production-key fixture + helper):
  - fake installer succeeds, result `applied`, installed `--version` 1.0.9;
  - failing installer leaves installed version 1.0.8 after rollback, result
    `rolled_back`; partial/tampered signature rejected.
- `scripts/gui/accept.py --gallery` captures the new Updates workspace.
- Linux preview smoke (`--visual`, `--idle`).

## Not verified / Windows acceptance still required

- **No Windows runtime in this sandbox**: Windows build/installer/helper
  execution, silent Inno upgrade between two real installed versions
  (v1.0.8 -> v1.0.9 signed fixture), restart/health check, locked-file
  handling, antivirus interference, UAC/per-user install location and
  `--version` health check on Windows are **not** claimed as verified here.
  The helper and rollback logic are exercised with a Linux shell-installer
  fixture; that is not a substitute for Windows acceptance.
- Required Windows acceptance test: build/install v1.0.8, publish or host a
  signed v1.0.9 test fixture in an isolated test repo/endpoint, run Check →
  Download and install → Restart, verify settings/keys/hosts/snippets/themes/
  workspaces preserved, cancel mid-download, tamper package/signature,
  simulate installer failure and confirm rollback, and verify uninstall/
  reinstall. A separate `.github/workflows/updater-windows.yml` runner and
  protected signing secret are recommended; do not publish artificial
  releases to the production repository.
- Authenticode verification and certificate signing: pending certificate.
- OS reboot prevention relies on `/NORESTART` plus Inno directive; no reboot
  code exists in the helper.
