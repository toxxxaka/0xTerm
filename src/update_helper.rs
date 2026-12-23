//! Minimal detached updater helper for 0xTerm.
//!
//! Runs after the GUI and daemon have exited. Trust anchors are embedded in
//! this binary: the signed manifest payload carried by the plan is verified
//! with the production Ed25519 public key, then the plan fields, the staged
//! installer size/SHA-256, filename, platform/package type and upgrade
//! version are cross-checked. A single-instance lock prevents concurrent
//! installations. The verified installer is copied into a private execution
//! directory and re-hashed before launch; Inno Setup runs silently from an
//! argv array (never a shell), without rebooting. Current binaries are kept
//! for rollback, the installed `--version` is verified and previous binaries
//! are restored on failure. Only a successful install optionally restarts
//! 0xTerm.
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn trusted_public_key_hex() -> &'static str {
    #[cfg(feature = "updater-e2e")]
    {
        if let Some(key) = option_env!("XTERM_UPDATE_PUBKEY_E2E") {
            if !key.is_empty() {
                return key;
            }
        }
    }
    xterm_core::UPDATE_PUBLIC_KEY_HEX
}

#[derive(Clone, Debug, Deserialize)]
struct Plan {
    schema: u32,
    version: String,
    installer_path: String,
    installer_sha256: String,
    installer_size: u64,
    install_dir: String,
    app_exe: String,
    #[serde(default)]
    wait_pid: u32,
    #[serde(default)]
    restart: bool,
    rollback_dir: String,
    log_path: String,
    result_path: String,
    #[serde(default)]
    manifest_payload: String,
    #[serde(default)]
    manifest_signature: String,
}

/// Subset of the signed manifest payload used for independent re-verification.
#[derive(Debug, Deserialize)]
struct ManifestFields {
    schema: u32,
    version: String,
    platform: String,
    arch: String,
    package_type: String,
    filename: String,
    size: u64,
    sha256: String,
}

#[derive(Serialize)]
struct HelperResult {
    status: String,
    version: String,
    detail: String,
    time: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sha256_file(path: &Path) -> Result<(u64, String), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok((total, hex))
}

fn append_log(plan: &Plan, line: &str) {
    use std::io::Write;
    let path = Path::new(&plan.result_path)
        .parent()
        .map(|p| p.join("updater.log"))
        .unwrap_or_else(|| PathBuf::from("updater.log"));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "[{}] {line}", now());
    }
}

fn write_status(plan: &Plan, status: &str, detail: &str) {
    let result = HelperResult {
        status: status.into(),
        version: plan.version.clone(),
        detail: detail.into(),
        time: now(),
    };
    if let Some(parent) = Path::new(&plan.result_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&result) {
        let _ = std::fs::write(&plan.result_path, bytes);
    }
}

fn write_result(plan: &Plan, status: &str, detail: &str) {
    write_status(plan, status, detail);
    append_log(plan, &format!("result {status}: {detail}"));
}

/// Record a phase before it can block/fail so a terminated helper still
/// leaves the last reached phase in last-result.json and updater.log.
fn log_phase(plan: &Plan, phase: &str, detail: &str) {
    append_log(plan, &format!("phase {phase}: {detail}"));
    write_status(plan, "running", &format!("{phase}: {detail}"));
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 180
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !name.contains("..")
}

fn expected_platform() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn expected_package_type() -> &'static str {
    if cfg!(windows) {
        "windows-inno-installer"
    } else if cfg!(target_os = "macos") {
        "macos-dmg"
    } else {
        "linux-tar"
    }
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// Parse `major.minor.patch[-pre][+build]` and compare by SemVer precedence.
fn version_key(v: &str) -> Option<(u64, u64, u64, Vec<String>)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, _build) = v.split_once('+').unwrap_or((v, ""));
    let (core, pre) = rest_set(core);
    let mut nums = core.split('.');
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    let patch = nums.next()?.parse().ok()?;
    let pre = if pre.is_empty() {
        Vec::new()
    } else {
        pre.split('.').map(str::to_owned).collect()
    };
    Some((major, minor, patch, pre))
}

fn rest_set(v: &str) -> (&str, &str) {
    match v.split_once('-') {
        Some((core, pre)) => (core, pre),
        None => (v, ""),
    }
}

fn is_newer(available: &str, installed: &str) -> bool {
    let (Some(a), Some(b)) = (version_key(available), version_key(installed)) else {
        return false;
    };
    if (a.0, a.1, a.2) != (b.0, b.1, b.2) {
        return (a.0, a.1, a.2) > (b.0, b.1, b.2);
    }
    match (a.3.is_empty(), b.3.is_empty()) {
        (true, true) => false,
        (true, false) => true,
        (false, true) => false,
        (false, false) => {
            for (x, y) in a.3.iter().zip(b.3.iter()) {
                if x == y {
                    continue;
                }
                let nx = x.parse::<u64>();
                let ny = y.parse::<u64>();
                return match (nx, ny) {
                    (Ok(nx), Ok(ny)) => nx > ny,
                    (Ok(_), Err(_)) => false,
                    (Err(_), Ok(_)) => true,
                    (Err(_), Err(_)) => x > y,
                };
            }
            a.3.len() > b.3.len()
        }
    }
}

fn wait_for_pid(pid: u32, timeout: Duration) -> bool {
    if pid == 0 {
        return true;
    }
    let start = Instant::now();
    loop {
        if !process_alive(pid) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let r = WaitForSingleObject(handle, 0);
        CloseHandle(handle);
        r == WAIT_TIMEOUT && r != WAIT_OBJECT_0
    }
}

#[cfg(all(unix, target_os = "linux"))]
fn process_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Single-instance installation lock shared with the GUI.
struct InstallLock {
    path: PathBuf,
}

impl InstallLock {
    fn acquire() -> Result<Self, String> {
        let root = xterm_core::platform::config_root()
            .map_err(|e| format!("config root: {e:#}"))?
            .join("updates");
        std::fs::create_dir_all(&root).map_err(|e| format!("ensure {}: {e}", root.display()))?;
        let path = root.join("install.lock");
        if let Ok(text) = std::fs::read_to_string(&path) {
            let created = text
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let age = now().saturating_sub(created);
            if age <= 30 * 60 {
                return Err("Another update installation is already in progress".into());
            }
            // Stale lock from a crashed helper.
            let _ = std::fs::remove_file(&path);
        }
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "Another update installation is already in progress".to_string())?;
        let _ = writeln!(file, "{} helper-{}", now(), std::process::id());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(Self { path })
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn copy_binaries(from: &Path, to: &Path, names: &[&str]) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("mkdir {}: {e}", to.display()))?;
    for name in names {
        let src = from.join(name);
        if src.is_file() {
            let dst = to.join(name);
            std::fs::copy(&src, &dst).map_err(|e| format!("backup {}: {e}", src.display()))?;
        }
    }
    Ok(())
}

fn restore_binaries(from: &Path, to: &Path, names: &[&str]) -> Result<(), String> {
    let mut restored = 0;
    for name in names {
        let src = from.join(name);
        if src.is_file() {
            let dst = to.join(name);
            // Retry briefly in case antivirus/shell still releases a handle.
            let mut last = None;
            for _ in 0..20 {
                match std::fs::copy(&src, &dst) {
                    Ok(_) => {
                        last = None;
                        restored += 1;
                        break;
                    }
                    Err(e) => {
                        last = Some(e);
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            if let Some(e) = last {
                return Err(format!("restore {}: {e}", dst.display()));
            }
        }
    }
    if restored == 0 {
        return Err("no rollback files were available".into());
    }
    Ok(())
}

fn run_checked(
    mut cmd: std::process::Command,
    timeout: Duration,
) -> Result<std::process::Output, String> {
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn: {e}"))?;
    // Drain both pipes on helper threads while waiting: Inno Setup or the
    // installed executable may emit output larger than the pipe buffer, and
    // an undrained pipe would block the child until the 600 s timeout.
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = out_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = err_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timed out".into());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    };
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn installed_exe(plan: &Plan) -> std::result::Result<PathBuf, String> {
    let dir = Path::new(&plan.install_dir);
    let primary = if cfg!(windows) {
        dir.join("0xTerm.exe")
    } else {
        dir.join("xterm")
    };
    if primary.is_file() {
        return Ok(primary);
    }
    for name in ["xterm.exe", "xterm", "0xTerm.exe"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!("installed executable missing in {}", dir.display()))
}

fn installed_version(plan: &Plan) -> Result<String, String> {
    let exe = installed_exe(plan)?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--version");
    let out = run_checked(cmd, Duration::from_secs(20))?;
    if !out.status.success() {
        return Err(format!("installed --version exited with {}", out.status));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let after = text
        .split("0xTerm ")
        .nth(1)
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string();
    if after.is_empty() {
        return Err(format!("unexpected --version output: {}", text.trim()));
    }
    Ok(after)
}

fn verify_installed(plan: &Plan) -> Result<(), String> {
    let actual = installed_version(plan)?;
    if !actual.eq_ignore_ascii_case(&plan.version) {
        return Err(format!(
            "installed version mismatch: expected {}, got {actual}",
            plan.version
        ));
    }
    Ok(())
}

fn restart_app(plan: &Plan) -> Result<std::process::Child, String> {
    let exe = Path::new(&plan.app_exe);
    if !exe.is_file() {
        return Err(format!("restart executable missing: {}", exe.display()));
    }
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    cmd.spawn()
        .map_err(|e| format!("restart {}: {e}", exe.display()))
}

/// Verify the signed manifest carried by the plan and cross-check it against
/// the plan fields and the running helper's platform.
fn verify_manifest(plan: &Plan) -> Result<ManifestFields, String> {
    if plan.schema != 1 {
        return Err(format!("unsupported plan schema {}", plan.schema));
    }
    if plan.manifest_payload.is_empty() || plan.manifest_signature.is_empty() {
        return Err("plan does not carry a signed update manifest".into());
    }
    let key = hex_decode(trusted_public_key_hex())
        .filter(|k| k.len() == 32)
        .ok_or_else(|| "embedded update public key is invalid".to_string())?;
    let sig = hex_decode(&plan.manifest_signature)
        .ok_or_else(|| "malformed manifest signature".to_string())?;
    if sig.len() != 64 {
        return Err("malformed manifest signature".into());
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(plan.manifest_payload.as_bytes(), &sig)
        .map_err(|_| "update manifest signature verification failed".to_string())?;
    let fields: ManifestFields = serde_json::from_str(&plan.manifest_payload)
        .map_err(|e| format!("malformed signed manifest payload: {e}"))?;
    if fields.schema != 1 {
        return Err(format!("unsupported manifest schema {}", fields.schema));
    }
    if fields.platform != expected_platform()
        || fields.arch != std::env::consts::ARCH
        || fields.package_type != expected_package_type()
    {
        return Err(format!(
            "update package is for {}/{}/{} but this host needs {}/{}/{}",
            fields.platform,
            fields.arch,
            fields.package_type,
            expected_platform(),
            std::env::consts::ARCH,
            expected_package_type()
        ));
    }
    if fields.version != plan.version {
        return Err("signed manifest version does not match the install plan".into());
    }
    if fields.size == 0 || fields.size != plan.installer_size {
        return Err("signed manifest size does not match the install plan".into());
    }
    if !fields
        .sha256
        .eq_ignore_ascii_case(plan.installer_sha256.trim())
    {
        return Err("signed manifest SHA-256 does not match the install plan".into());
    }
    if !valid_filename(&fields.filename) {
        return Err("signed manifest has an unsafe file name".into());
    }
    let plan_name = Path::new(&plan.installer_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if plan_name != fields.filename {
        return Err("staged installer file name does not match the signed manifest".into());
    }
    Ok(fields)
}

fn apply(plan: &Plan) -> Result<(), String> {
    log_phase(
        plan,
        "verify_manifest",
        &format!("version={} installer={}", plan.version, plan.installer_path),
    );
    let fields = verify_manifest(plan)?;
    log_phase(plan, "lock", "acquiring single-instance install lock");
    let _lock = InstallLock::acquire()?;
    let installer = PathBuf::from(&plan.installer_path);
    let meta =
        std::fs::symlink_metadata(&installer).map_err(|e| format!("installer missing: {e}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("installer is not a regular file".into());
    }
    let (size, digest) = sha256_file(&installer)?;
    if size != fields.size {
        return Err(format!(
            "installer size mismatch: expected {}, got {size}",
            fields.size
        ));
    }
    if !digest.eq_ignore_ascii_case(fields.sha256.trim()) {
        return Err("installer SHA-256 mismatch".into());
    }
    log_phase(
        plan,
        "verify_installer",
        &format!("sha256={digest} size={size}"),
    );
    let install_dir = PathBuf::from(&plan.install_dir);
    if !install_dir.is_dir() {
        return Err("install directory is missing".into());
    }
    let app_exe = PathBuf::from(&plan.app_exe);
    if app_exe.parent() != Some(install_dir.as_path()) {
        return Err("restart executable is outside the install directory".into());
    }
    // Reject downgrades/replays independently of the GUI: the signed target
    // version must be newer than the currently installed executable.
    let current = installed_version(plan)?;
    if !is_newer(&fields.version, &current) {
        return Err(format!(
            "update version {} is not newer than installed {current}; downgrade refused",
            fields.version
        ));
    }
    log_phase(
        plan,
        "wait_gui_exit",
        &format!("waiting pid={} installed={current}", plan.wait_pid),
    );
    if !wait_for_pid(plan.wait_pid, Duration::from_secs(90)) {
        return Err("the running 0xTerm process did not exit in time".into());
    }
    // Give the daemon/child processes a brief moment to release file handles.
    std::thread::sleep(Duration::from_millis(800));
    // Copy the verified installer into a private directory and verify the
    // copy; execute only that copy to shrink the verify/execute window.
    let exec_root = xterm_core::platform::config_root()
        .map_err(|e| format!("config root: {e:#}"))?
        .join("updates")
        .join("exec");
    std::fs::create_dir_all(&exec_root).map_err(|e| format!("exec dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exec_root, std::fs::Permissions::from_mode(0o700));
    }
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let exec_dir = exec_root.join(&nonce);
    std::fs::create_dir_all(&exec_dir)
        .map_err(|e| format!("exec dir {}: {e}", exec_dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exec_dir, std::fs::Permissions::from_mode(0o700));
    }
    let exec_path = exec_dir.join(&fields.filename);
    let copy_ok = || -> Result<(), String> {
        let mut src =
            std::fs::File::open(&installer).map_err(|e| format!("open installer: {e}"))?;
        let mut dst_opts = std::fs::OpenOptions::new();
        dst_opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            dst_opts.mode(0o700);
        }
        let mut dst = dst_opts
            .open(&exec_path)
            .map_err(|e| format!("stage installer copy: {e}"))?;
        std::io::copy(&mut src, &mut dst).map_err(|e| format!("copy installer: {e}"))?;
        drop(dst);
        let (copy_size, copy_hash) = sha256_file(&exec_path)?;
        if copy_size != fields.size || !copy_hash.eq_ignore_ascii_case(fields.sha256.trim()) {
            return Err("staged installer copy failed verification".into());
        }
        Ok(())
    };
    if let Err(e) = copy_ok() {
        let _ = std::fs::remove_dir_all(&exec_dir);
        return Err(e);
    }
    log_phase(
        plan,
        "stage_installer",
        &format!("verified copy at {}", exec_path.display()),
    );
    let rollback = PathBuf::from(&plan.rollback_dir);
    let backup_result = copy_binaries(
        &install_dir,
        &rollback,
        &["0xTerm.exe", "xterm.exe", "xterm", "xtermd.exe", "xtermd"],
    );
    if let Err(e) = backup_result {
        let _ = std::fs::remove_dir_all(&exec_dir);
        return Err(e);
    }
    log_phase(
        plan,
        "backup",
        &format!("previous binaries saved to {}", rollback.display()),
    );
    let mut cmd = std::process::Command::new(&exec_path);
    if let Some(dir) = exec_path.parent() {
        cmd.current_dir(dir);
    }
    cmd.arg("/VERYSILENT")
        .arg("/SUPPRESSMSGBOXES")
        .arg("/NORESTART")
        .arg("/CLOSEAPPLICATIONS")
        .arg("/RESTARTAPPLICATIONS=no")
        .arg("/NORELAUNCH");
    // Inno Setup documents `/DIR="x:\dirname"` and `/LOG="file"` forms. The
    // standard Windows argv quoting would produce `"/DIR=x:\dirname"` (the
    // whole argument quoted), which Inno Setup's command-line parser can
    // reject for paths with spaces/Unicode. Emit the documented raw form.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let quote = |v: &str| format!("\"{}\"", v.replace('"', ""));
        cmd.raw_arg(format!("/LOG={}", quote(&plan.log_path)));
        cmd.raw_arg(format!("/DIR={}", quote(&plan.install_dir)));
    }
    #[cfg(not(windows))]
    {
        cmd.arg(format!("/LOG={}", plan.log_path));
        cmd.arg(format!("/DIR={}", plan.install_dir));
    }
    log_phase(
        plan,
        "installer_launch",
        &format!(
            "exe={} dir={} log={}",
            exec_path.display(),
            plan.install_dir,
            plan.log_path
        ),
    );
    let outcome = run_checked(cmd, Duration::from_secs(600));
    let _ = std::fs::remove_dir_all(&exec_dir);
    match &outcome {
        Err(e) => log_phase(plan, "installer_run", &format!("error: {e}")),
        Ok(out) => log_phase(
            plan,
            "installer_exit",
            &format!(
                "code={:?} success={}",
                out.status.code(),
                out.status.success()
            ),
        ),
    }
    let fail_reason = match outcome {
        Err(e) => Some(format!("installer failed to run: {e}")),
        Ok(out) if !out.status.success() => Some(format!("installer exited with {}", out.status)),
        Ok(_) => {
            log_phase(
                plan,
                "verify_version",
                "checking installed executable --version",
            );
            verify_installed(plan).err()
        }
    };
    if let Some(reason) = fail_reason {
        log_phase(plan, "rollback", &format!("reason: {reason}"));
        let rollback_note = match restore_binaries(
            &rollback,
            &install_dir,
            &["0xTerm.exe", "xterm.exe", "xterm", "xtermd.exe", "xtermd"],
        ) {
            Ok(()) => "previous binaries restored".to_string(),
            Err(e) => format!("rollback failed: {e}"),
        };
        return Err(format!("{reason}; {rollback_note}"));
    }
    log_phase(
        plan,
        "verified",
        &format!("installed version {}", plan.version),
    );
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut plan_path = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--plan" => plan_path = args.next(),
            "--version" => {
                println!("0xTerm update helper 1");
                return;
            }
            _ => {}
        }
    }
    let Some(plan_path) = plan_path else {
        eprintln!("usage: xterm-update-helper --plan <pending-install.json>");
        std::process::exit(2);
    };
    let text = match std::fs::read_to_string(&plan_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read plan: {e}");
            std::process::exit(3);
        }
    };
    let plan: Plan = match serde_json::from_str(&text) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("malformed plan: {e}");
            std::process::exit(3);
        }
    };
    log_phase(
        &plan,
        "helper_start",
        &format!(
            "pid={} schema={} version={}",
            std::process::id(),
            plan.schema,
            plan.version
        ),
    );
    match apply(&plan) {
        Ok(()) => {
            let mut detail = "installer succeeded and version verified".to_string();
            if plan.restart {
                log_phase(&plan, "restart", "launching updated application");
                match restart_app(&plan) {
                    Ok(child) => {
                        detail.push_str(&format!("; updated app started pid={}", child.id()));
                        append_log(&plan, &format!("phase restart: started pid={}", child.id()));
                    }
                    Err(e) => {
                        detail.push_str(&format!("; restart failed: {e}"));
                        append_log(&plan, &format!("phase restart_error: {e}"));
                    }
                }
            }
            write_result(&plan, "applied", &detail);
        }
        Err(e) => {
            if e.contains("already in progress") {
                write_result(&plan, "busy", &e);
                std::process::exit(4);
            }
            let mut detail = e;
            if plan.restart {
                log_phase(
                    &plan,
                    "recover_restart",
                    "reopening previous application after rollback",
                );
                match restart_app(&plan) {
                    Ok(child) => {
                        detail.push_str(&format!("; previous app restarted pid={}", child.id()));
                    }
                    Err(err) => detail.push_str(&format!("; previous app restart failed: {err}")),
                }
            }
            append_log(&plan, &format!("failure: {detail}"));
            write_result(&plan, "rolled_back", &detail);
            std::process::exit(1);
        }
    }
}
