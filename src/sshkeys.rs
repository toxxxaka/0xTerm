//! Graphical SSH key management using system ssh-keygen and OpenSSH.
use crate::{session, ssh::Connection};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
            (Path::new(&self.private_path).is_absolute()
                || (self.private_path.is_empty() && Path::new(&self.public_path).is_absolute()))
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
pub fn probe(path: &Path) -> Result<(String, String, String, String)> {
    ensure!(path.is_file(), "Key file does not exist");
    let out = crate::exec::background(crate::exec::cached("ssh-keygen")?)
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
        .map(|p| p.trim_matches(['(', ')']))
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
    let (key_type, fingerprint, comment, mut public_path) = probe(private)?;
    let public_only = russh::keys::PublicKey::read_openssh_file(private).is_ok();
    if public_only {
        public_path = private.to_string_lossy().into_owned();
    } else if !public_path.is_empty() {
        let pk = russh::keys::PublicKey::read_openssh_file(Path::new(&public_path))?;
        ensure!(
            pk.fingerprint(russh::keys::HashAlg::Sha256).to_string() == fingerprint,
            "Public/private fingerprint mismatch"
        );
    }
    let mut list = load()?;
    let rec = KeyRecord {
        id: new_id(&list),
        name: name.trim().to_string(),
        private_path: if public_only {
            String::new()
        } else {
            private.to_string_lossy().into_owned()
        },
        public_path,
        key_type,
        fingerprint,
        comment,
        folder: folder.trim().to_string(),
        encrypted: russh::keys::PrivateKey::read_openssh_file(private)
            .is_ok_and(|k| k.is_encrypted()),
        created: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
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
    bits: usize,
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
    let path = folder.join(format!("{}-{}", slug, new_id(&[])));
    ensure!(!path.exists(), "Key file already exists");
    use russh::keys::ssh_key::{
        private::RsaKeypair, rand_core::OsRng, Algorithm, LineEnding, PrivateKey,
    };
    let mut key = if rsa {
        PrivateKey::new(RsaKeypair::random(&mut OsRng, bits)?.into(), name)?
    } else {
        PrivateKey::random(&mut OsRng, Algorithm::Ed25519)?
    };
    key.set_comment(name);
    let public = key.public_key().to_openssh()?;
    if !passphrase.is_empty() {
        key = key.encrypt(&mut OsRng, passphrase)?;
    }
    write_new(&path, key.to_openssh(LineEnding::LF)?.as_bytes())?;
    write_new(
        &path.with_extension("pub"),
        format!("{public}\n").as_bytes(),
    )?;
    import_path(name, &path, folder_tag)
}
pub fn remove(id: u64, delete_files: bool) -> Result<()> {
    let mut list = load()?;
    if let Some(pos) = list.iter().position(|k| k.id == id) {
        let rec = list.remove(pos);
        if delete_files {
            let managed = xterm_core::platform::config_root()?.join("ssh-keys");
            for path in [&rec.private_path, &rec.public_path] {
                let file = Path::new(path);
                if file.parent() == Some(managed.as_path()) && file.is_file() {
                    std::fs::remove_file(file)?;
                }
            }
        }
        let _ = crate::vault::delete_secret(&format!("ssh-key-pass:{id}"));
        save(&list)?;
    }
    Ok(())
}
fn write_new(dest: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    ensure!(dest.is_absolute(), "Select an absolute path for a new file");
    let mut opts = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.write(true).create_new(true).open(dest)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
pub fn import_text(name: &str, material: &str, folder: &str, private: bool) -> Result<KeyRecord> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 80 && !name.chars().any(char::is_control),
        "Enter an identity name"
    );
    let dir = xterm_core::platform::config_root()?.join("ssh-keys");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("import-{}", new_id(&[])));
    let public = path.with_extension("pub");
    let text = material.trim();
    if private {
        let key = russh::keys::PrivateKey::from_openssh(text)
            .map_err(|_| anyhow::anyhow!("Expected one OpenSSH private key"))?;
        let pubkey = key.public_key().to_openssh()?;
        write_new(&path, format!("{text}\n").as_bytes())?;
        write_new(&public, format!("{pubkey}\n").as_bytes())?;
        import_path(name, &path, folder)
    } else {
        let key = russh::keys::PublicKey::from_openssh(text)
            .map_err(|_| anyhow::anyhow!("Expected one OpenSSH public key"))?;
        write_new(&public, format!("{}\n", key.to_openssh()?).as_bytes())?;
        import_path(name, &public, folder)
    }
}
pub fn export_public(rec: &KeyRecord, dest: &Path) -> Result<()> {
    let pubkey = rec.public_key()?;
    write_new(dest, format!("{pubkey}\n").as_bytes())
}
pub fn export_private(rec: &KeyRecord, dest: &Path) -> Result<()> {
    let bytes = std::fs::read(&rec.private_path)?;
    write_new(dest, &bytes)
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
    if rec.private_path.is_empty() || rec.encrypted {
        return Ok("Deployed. Sign in with the corresponding private key to verify.".into());
    }
    let mut verify = host.clone();
    verify.auth = crate::ssh::AuthMethod::Key;
    verify.identity = rec.private_path.clone();
    verify.password.clear();
    verify.passphrase.clear();
    crate::ssh::run_ssh_command(&verify, Some("true"))
        .context("Key appended but verification failed")?;
    let _ = deploy;
    Ok(format!("Deployed and verified on {}", host.name))
}
pub fn associated_hosts(rec: &KeyRecord) -> Vec<String> {
    crate::ssh::load()
        .unwrap_or_default()
        .into_iter()
        .filter(|h| {
            (!rec.private_path.is_empty() && h.identity == rec.private_path)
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

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an empty, isolated XDG_CONFIG_HOME and ssh-keygen"]
fn encrypted_identity_lifecycle() -> Result<()> {
    let root = xterm_core::platform::config_root()?;
    ensure!(
        !root.exists()
            && root
                .parent()
                .is_some_and(|p| p.join("fixture-marker").is_file()),
        "use a fresh test directory"
    );
    let keys = root.join("ssh-keys");
    let external = root.join("external");
    let rsa = generate(&keys, "test rsa", true, 3072, "fixture password", "lab")?;
    assert!(rsa.encrypted);
    let pk = russh::keys::PrivateKey::read_openssh_file(Path::new(&rsa.private_path))?;
    assert!(pk.decrypt("incorrect").is_err());
    assert_eq!(
        pk.decrypt("fixture password")?.public_key().to_openssh()?,
        rsa.public_key()?
    );
    export_private(&rsa, &external)?;
    assert!(export_private(&rsa, &external).is_err());
    export_public(&rsa, &external.with_extension("pub"))?;
    let reference = import_path("external", &external, "")?;
    let public = import_text("public", &rsa.public_key()?, "", false)?;
    let private = import_text("private", &std::fs::read_to_string(&external)?, "", true)?;
    assert!(public.private_path.is_empty() && private.encrypted);
    let saved = load()?;
    assert_eq!(saved.len(), 4);
    for rec in [&rsa, &reference, &public, &private] {
        assert_eq!(rec.fingerprint, rsa.fingerprint);
        remove(rec.id, true)?;
    }
    assert!(load()?.is_empty() && external.is_file() && external.with_extension("pub").is_file());
    assert_eq!(std::fs::read_dir(keys)?.count(), 0);
    Ok(())
}
