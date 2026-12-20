//! Local credential vault. Windows uses per-user DPAPI (CryptProtectData);
//! Unix uses a local user-only key. This does not protect against account compromise.
#[cfg(windows)]
use anyhow::Context;
use anyhow::Result;
use std::{collections::BTreeMap, fs};

const FILE: &str = "secrets.dat";

fn encode(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}
fn decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let digit = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        out.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Some(out)
}

#[cfg(windows)]
mod dpapi {
    use anyhow::{bail, Result};
    use std::ptr;
    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut core::ffi::c_void,
            prompt: *mut core::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut core::ffi::c_void,
            prompt: *mut core::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(ptr: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    pub fn protect(plain: &[u8]) -> Result<Vec<u8>> {
        let input = DataBlob {
            cb_data: plain.len() as u32,
            pb_data: plain.as_ptr() as *mut u8,
        };
        let mut out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            bail!("DPAPI CryptProtectData failed");
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize) }.to_vec();
        unsafe { LocalFree(out.pb_data as *mut _) };
        Ok(bytes)
    }
    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>> {
        let input = DataBlob {
            cb_data: cipher.len() as u32,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let mut out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            bail!("DPAPI CryptUnprotectData failed");
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize) }.to_vec();
        unsafe { LocalFree(out.pb_data as *mut _) };
        Ok(bytes)
    }
}

fn path() -> Result<std::path::PathBuf> {
    Ok(xterm_core::platform::config_root()?.join(FILE))
}
fn load_all() -> Result<BTreeMap<String, String>> {
    let text = match fs::read_to_string(path()?) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e.into()),
    };
    Ok(text
        .lines()
        .filter_map(|line| line.rsplit_once(':'))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}
fn store_all(map: &BTreeMap<String, String>) -> Result<()> {
    let mut text = String::new();
    for (k, v) in map {
        text.push_str(k);
        text.push(':');
        text.push_str(v);
        text.push('\n');
    }
    crate::session::atomic(&path()?, text.as_bytes())
}
pub fn set_secret(key: &str, value: &str) -> Result<()> {
    let mut map = load_all()?;
    if value.is_empty() {
        map.remove(key);
    } else {
        #[cfg(windows)]
        let stored = dpapi::protect(value.as_bytes()).context("protect credential with DPAPI")?;
        #[cfg(not(windows))]
        let stored = encrypt(key, value.as_bytes())?;
        map.insert(key.to_owned(), encode(&stored));
    }
    store_all(&map)
}
pub fn get_secret(key: &str) -> Option<String> {
    let map = load_all().ok()?;
    let blob = decode(map.get(key)?)?;
    #[cfg(windows)]
    let plain = dpapi::unprotect(&blob).ok()?;
    #[cfg(not(windows))]
    let plain = decrypt(key, &blob).ok()?;
    String::from_utf8(plain).ok()
}
pub fn delete_secret(key: &str) -> Result<()> {
    let mut map = load_all()?;
    map.remove(key);
    store_all(&map)
}

/// Все секреты в открытом виде — только для зашифрованной резервной копии.
pub fn export_all() -> Result<BTreeMap<String, String>> {
    let map = load_all()?;
    let mut out = BTreeMap::new();
    for (key, _) in map {
        let plain = get_secret(&key)
            .ok_or_else(|| anyhow::anyhow!("A vault entry is unreadable. Backup cancelled."))?;
        out.insert(key, plain);
    }
    Ok(out)
}

/// Импорт секретов из резервной копии: значения защищаются хранилищем
/// текущей платформы.
pub fn import_all(map: &BTreeMap<String, String>) -> Result<()> {
    for (key, value) in map {
        if value.is_empty() {
            delete_secret(key)?;
        } else {
            set_secret(key, value)?;
        }
    }
    Ok(())
}
pub fn vault_kind() -> &'static str {
    if cfg!(windows) {
        "Windows DPAPI (per-user)"
    } else {
        "ChaCha20-Poly1305 · local 0600 key (same account)"
    }
}

#[cfg(not(windows))]
fn cipher(create: bool) -> Result<chacha20poly1305::ChaCha20Poly1305> {
    use chacha20poly1305::KeyInit;
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let path = path()?.with_file_name("vault.key");
    if create && !path.exists() {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|_| anyhow::anyhow!("No OS random source"))?;
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(&key)?;
        file.sync_all()?;
    }
    chacha20poly1305::ChaCha20Poly1305::new_from_slice(&fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("Invalid vault key"))
}
#[cfg(not(windows))]
fn encrypt(id: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, Payload};
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("No OS random source"))?;
    let data = cipher(true)?
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: bytes,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("Vault encryption failed"))?;
    Ok([b"\xffXT1".as_slice(), &nonce, &data].concat())
}
#[cfg(not(windows))]
fn decrypt(id: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, Payload};
    let Some(data) = bytes.strip_prefix(b"\xffXT1") else {
        return Ok(bytes.to_vec());
    };
    anyhow::ensure!(data.len() >= 28, "Truncated vault entry");
    cipher(false)?
        .decrypt(
            (&data[..12]).into(),
            Payload {
                msg: &data[12..],
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("Vault authentication failed"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip_secret() {
        let key = format!("ssh-password:{}", std::process::id());
        super::set_secret(&key, "s3cret-привет").unwrap();
        assert_eq!(super::get_secret(&key).as_deref(), Some("s3cret-привет"));
        super::delete_secret(&key).unwrap();
        assert!(super::get_secret(&key).is_none());
    }
}
