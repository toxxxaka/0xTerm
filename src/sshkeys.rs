//! Graphical SSH key management using system ssh-keygen and OpenSSH.
use crate::{session, ssh::Connection};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const FILE: &str = "keys.json";
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct KeyRecord {
    pub id: u64,
    pub name: String,
    pub private_path: String,
    pub public_path: String,
    pub key_type: String,
    pub fingerprint: String,
    pub comment: String,
    pub encrypted: bool,
    pub folder: String,
    pub favorite: bool,
    pub created: u64,
}
impl KeyRecord {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.len() <= 80
                && !self.name.chars().any(char::is_control),
            "Key name must be 1–80 visible characters"
        );
        ensure!(
            Path::new(&self.private_path).is_absolute()
                && !self.private_path.chars().any(char::is_control),
            "Private key path must be absolute"
        );
        ensure!(!self.public_path.contains('\0'), "Invalid public key path");
        Ok(())
    }
    pub fn public_key(&self) -> Result<String> {
        let text = if !self.public_path.is_empty() {
            std::fs::read_to_string(&self.public_path)?
        } else {
            std::fs::read_to_string(format!("{}.pub", self.private_path))?
        };
        let line = text
            .lines()
            .next()
            .context("Empty public key")?
            .trim()
            .to_string();
        validate_public_key(&line)?;
        Ok(line)
    }
}
pub fn validate_public_key(line: &str) -> Result<()> {
    ensure!(
        line.len() <= 16384
            && !line.chars().any(char::is_control)
            && (line.starts_with("ssh-ed25519 ")
                || line.starts_with("ssh-rsa ")
                || line.starts_with("ecdsa-sha2-")
                || line.starts_with("sk-ssh-")),
        "Not an OpenSSH public key line"
    );
    Ok(())
}
pub fn load() -> Result<Vec<KeyRecord>> {
    let list: Vec<KeyRecord> = session::read(FILE)?.unwrap_or_default();
    for k in &list {
        k.validate()?;
    }
    Ok(list)
}
pub fn save(list: &[KeyRecord]) -> Result<()> {
    session::write(FILE, &list.to_vec())
}
pub fn new_id(list: &[KeyRecord]) -> u64 {
    let mut id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        .max(1);
    while list.iter().any(|k| k.id == id) {
        id += 1;
    }
    id
}
fn run_keygen(args: &[&str], passphrase: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("ssh-keygen");
    cmd.args(args);
    // ssh-keygen accepts -N <passphrase>; never log args.
    if let Some(p) = passphrase {
        cmd.args(["-N", p]);
    }
    cmd.stdin(std::process::Stdio::null());
    let out = cmd.output().context("run ssh-keygen (OpenSSH client)")?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        anyhow::bail!(
            "ssh-keygen failed: {}",
            xterm_core::security::redact_text(text.trim())
        );
    }
    Ok(text)
}
pub fn probe(path: &Path) -> Result<(String, String, String, String)> {
    ensure!(path.is_file(), "Key file does not exist");
    let out = Command::new("ssh-keygen")
        .args(["-lf", &path.to_string_lossy()])
        .output()
        .context("run ssh-keygen -lf")?;
    ensure!(out.status.success(), "ssh-keygen could not read key");
    let text = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = text.split_whitespace().collect();
    let fingerprint = parts
        .iter()
        .find(|p| p.contains("SHA256:") || p.contains("MD5:"))
        .copied()
        .unwrap_or("")
        .to_string();
    let key_type = text
        .split_whitespace()
        .find(|p| {
            p.starts_with("ED25519")
                || p.starts_with("RSA")
                || p.starts_with("ECDSA")
                || p.starts_with("sk-ssh")
        })
        .unwrap_or("SSH")
        .to_string();
    let comment = text
        .trim()
        .split(" (")
        .next()
        .and_then(|s| s.split_whitespace().nth(2))
        .unwrap_or("")
        .to_string();
    let mut public_path = PathBuf::from(format!("{}.pub", path.display()));
    if !public_path.is_file() {
        public_path = PathBuf::new();
    }
    Ok((
        key_type,
        fingerprint,
        comment,
        if public_path.is_file() {
            public_path.to_string_lossy().into_owned()
        } else {
            String::new()
        },
    ))
}
pub fn import_path(name: &str, private: &Path, folder: &str) -> Result<KeyRecord> {
    let (key_type, fingerprint, comment, public_path) = probe(private)?;
    let mut list = load()?;
    let rec = KeyRecord {
        id: new_id(&list),
        name: name.trim().to_string(),
        private_path: private.to_string_lossy().into_owned(),
        public_path,
        key_type,
        fingerprint,
        comment,
        folder: folder.trim().to_string(),
        encrypted: false,
        ..Default::default()
    };
    rec.validate()?;
    list.push(rec.clone());
    save(&list)?;
    Ok(rec)
}
pub fn generate(
    folder: &Path,
    name: &str,
    rsa: bool,
    passphrase: &str,
    folder_tag: &str,
) -> Result<KeyRecord> {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    ensure!(
        !slug.trim_matches('-').is_empty(),
        "Key name must contain letters or digits"
    );
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{}-{}", slug, std::process::id()));
    ensure!(!path.exists(), "Key file already exists");
    let path_str = path.to_string_lossy().into_owned();
    let mut args: Vec<&str> = vec!["-q", "-t"];
    if rsa {
        args.push("rsa");
        args.extend(["-b", "3072"]);
    } else {
        args.push("ed25519");
    }
    args.extend(["-f", &path_str, "-C"]);
    let comment = format!("0xTerm {}", name.trim());
    args.push(&comment);
    run_keygen(&args, Some(passphrase))?;
    let mut rec = import_path(name, &path, folder_tag)?;
    rec.encrypted = !passphrase.is_empty();
    if !passphrase.is_empty() {
        crate::vault::set_secret(&format!("ssh-key-pass:{}", rec.id), passphrase)?;
    }
    let list = load()?;
    save(&list)?;
    Ok(rec)
}
pub fn remove(id: u64, delete_files: bool) -> Result<()> {
    let mut list = load()?;
    if let Some(pos) = list.iter().position(|k| k.id == id) {
        let rec = list.remove(pos);
        if delete_files {
            let managed = xterm_core::platform::config_root()?.join("ssh-keys");
            if Path::new(&rec.private_path).starts_with(managed) {
                let _ = std::fs::remove_file(&rec.private_path);
                if !rec.public_path.is_empty() {
                    let _ = std::fs::remove_file(&rec.public_path);
                }
            }
        }
        let _ = crate::vault::delete_secret(&format!("ssh-key-pass:{id}"));
        save(&list)?;
    }
    Ok(())
}
pub fn export_public(rec: &KeyRecord, dest: &Path) -> Result<()> {
    let pubkey = rec.public_key()?;
    crate::session::atomic(dest, format!("{pubkey}\n").as_bytes())
}
pub fn export_private(rec: &KeyRecord, dest: &Path) -> Result<()> {
    let bytes = std::fs::read(&rec.private_path)?;
    crate::session::atomic(dest, &bytes)
}
/// Graphical ssh-copy-id: append public key preserving existing entries and
/// avoid duplicates, set safe permissions, then verify using the key.
pub fn deploy_public_key(host: &Connection, rec: &KeyRecord) -> Result<String> {
    let pubkey = rec.public_key()?;
    validate_public_key(&pubkey)?;
    let quoted_line = pubkey.replace('\'', "'\\''");
    let remote = format!(
        "umask 077; mkdir -p \"$HOME/.ssh\"; chmod 700 \"$HOME/.ssh\"; touch \"$HOME/.ssh/authorized_keys\"; chmod 600 \"$HOME/.ssh/authorized_keys\"; line='{quoted_line}'; grep -qxF -- \"$line\" \"$HOME/.ssh/authorized_keys\" 2>/dev/null || printf '%s\\n' \"$line\" >> \"$HOME/.ssh/authorized_keys\""
    );
    let deploy = crate::ssh::run_ssh_command(host, Some(&remote))?;
    // Verify using the deployed key in batch mode.
    let mut verify = Command::new("ssh");
    verify.args([
        "-F",
        "none",
        "-o",
        "BatchMode=yes",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "PasswordAuthentication=no",
        "-o",
        "ConnectTimeout=10",
        "-i",
        &rec.private_path,
        "-p",
        &host.port.to_string(),
    ]);
    if !host.user.is_empty() {
        verify.args(["-l", &host.user]);
    }
    verify.args([&host.host, "true"]);
    let check = verify.output().context("verify deployed key")?;
    if check.status.success() {
        Ok(format!(
            "Public key deployed and verified for {}@{}:{} {}",
            host.user,
            host.host,
            host.port,
            if deploy.is_empty() {
                ""
            } else {
                "(output captured)"
            }
        ))
    } else {
        Err(anyhow::anyhow!(
            "Key appended but verification failed: {}",
            String::from_utf8_lossy(&check.stderr).trim()
        ))
    }
}
pub fn associated_hosts(rec: &KeyRecord) -> Vec<String> {
    crate::ssh::load()
        .unwrap_or_default()
        .into_iter()
        .filter(|h| {
            h.identity == rec.private_path
                || (!h.identity.is_empty()
                    && Path::new(&h.identity) == Path::new(&rec.private_path))
        })
        .map(|h| h.name)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_public_keys() {
        assert!(validate_public_key("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA test").is_ok());
        assert!(validate_public_key("ssh-rsa AAAA").is_ok());
        assert!(validate_public_key("ssh-ed25519 AAA\nrm -rf /").is_err());
        assert!(validate_public_key("command=evil ssh-rsa x").is_err());
    }
}
