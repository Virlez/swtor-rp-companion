//! Native OAuth helpers; the device credential never lives in settings.json.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) const REAUTH: &str = "Connexion Discord expirée ou révoquée";
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Resume {
    pub url: String,
    pub device: String,
}
impl Resume {
    pub(crate) fn new(url: &str, device: &str) -> Result<Self> {
        let (guild, secret) = device.split_once('.').context("Reprise invalide")?;
        ensure!(
            guild
                .parse::<u64>()
                .is_ok_and(|v| v > 0 && v.to_string() == guild)
                && secret.len() == 48
                && secret.bytes().all(|b| b.is_ascii_alphanumeric()),
            "Reprise invalide"
        );
        Ok(Self {
            url: crate::desktop::origin(url)?,
            device: device.into(),
        })
    }
}
#[derive(Clone, Deserialize)]
pub(crate) struct GuildChoice {
    pub id: String,
    pub name: String,
}
pub(crate) struct Pending {
    pub url: String,
    pub browser: String,
    pub ticket: String,
    pub expires: i64,
    pub next: std::time::Instant,
    pub guilds: Vec<GuildChoice>,
}
pub(crate) fn authorization_url(s: &str) -> Result<String> {
    let u = reqwest::Url::parse(s).context("Adresse Discord invalide")?;
    ensure!(
        u.scheme() == "https"
            && u.host_str() == Some("discord.com")
            && u.port_or_known_default() == Some(443)
            && u.username().is_empty()
            && u.password().is_none()
            && u.path() == "/oauth2/authorize"
            && u.fragment().is_none(),
        "Adresse Discord invalide"
    );
    Ok(u.to_string())
}
// Requests never follow redirects; the device credential is sent only to its saved origin.
pub(crate) fn post(origin: &str, endpoint: &str, data: Value) -> Result<Value> {
    let origin = crate::desktop::origin(origin)?;
    ensure!(
        matches!(endpoint, "start" | "poll" | "claim" | "refresh" | "logout"),
        "Action OAuth inconnue"
    );
    let r = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{origin}/auth/oauth/{endpoint}"))
        .json(&data)
        .send()
        .map_err(|_| anyhow::anyhow!("Service inaccessible ; le carnet local reste disponible"))?;
    let status = r.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        anyhow::bail!(REAUTH);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        anyhow::bail!("Connexion OAuth indisponible ; utilise /lier");
    }
    ensure!(
        status.is_success(),
        "Connexion Discord indisponible ; réessaie"
    );
    if status == reqwest::StatusCode::NO_CONTENT {
        return Ok(Value::Null);
    }
    Ok(r.json()?)
}
fn path(dir: &Path) -> PathBuf {
    dir.join("discord-session.dpapi")
}
pub(crate) fn clear(dir: &Path) -> Result<()> {
    match std::fs::remove_file(path(dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
#[cfg(not(windows))]
pub(crate) fn save(_: &Path, _: &Resume) -> Result<bool> {
    Ok(false)
}
#[cfg(not(windows))]
pub(crate) fn load(_: &Path) -> Result<Option<Resume>> {
    Ok(None)
}
#[cfg(windows)]
pub(crate) fn save(dir: &Path, resume: &Resume) -> Result<bool> {
    let encrypted = dpapi::protect(&serde_json::to_vec(resume)?)?;
    let tmp = dir.join("discord-session.dpapi.tmp");
    std::fs::write(&tmp, encrypted)?;
    std::fs::rename(tmp, path(dir))?;
    Ok(true)
}
#[cfg(windows)]
pub(crate) fn load(dir: &Path) -> Result<Option<Resume>> {
    let bytes = match std::fs::read(path(dir)) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(bytes.len() <= 16384, "Fichier de session invalide");
    let decrypted = dpapi::unprotect(&bytes)?;
    let saved: Resume =
        serde_json::from_slice(&decrypted).context("Session enregistrée invalide")?;
    Ok(Some(Resume::new(&saved.url, &saved.device)?))
}
#[cfg(windows)]
mod dpapi {
    use anyhow::{ensure, Result};
    use std::ffi::c_void;
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "Crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "Kernel32")]
    extern "system" {
        fn LocalFree(data: *mut c_void) -> *mut c_void;
    }
    fn transform(input: &[u8], protect: bool) -> Result<Vec<u8>> {
        ensure!(
            !input.is_empty() && input.len() <= 16384,
            "Taille de session invalide"
        );
        let source = Blob {
            len: input.len() as u32,
            data: input.as_ptr() as *mut u8,
        };
        let mut dest = Blob {
            len: 0,
            data: std::ptr::null_mut(),
        };
        // DPAPI reads the input blob; no machine-wide flag or UI. Windows allocates the output via LocalAlloc.
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &source,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    1,
                    &mut dest,
                )
            } else {
                CryptUnprotectData(
                    &source,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    1,
                    &mut dest,
                )
            }
        };
        if ok == 0 || dest.data.is_null() {
            if !dest.data.is_null() {
                unsafe {
                    LocalFree(dest.data.cast());
                }
            }
            anyhow::bail!("Protection de session Windows indisponible");
        }
        let bytes = unsafe {
            let v = std::slice::from_raw_parts(dest.data, dest.len as usize).to_vec();
            LocalFree(dest.data.cast());
            v
        };
        Ok(bytes)
    }
    pub(super) fn protect(input: &[u8]) -> Result<Vec<u8>> {
        transform(input, true)
    }
    pub(super) fn unprotect(input: &[u8]) -> Result<Vec<u8>> {
        transform(input, false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_url_must_be_discord_oauth_endpoint() {
        assert!(authorization_url("https://discord.com/oauth2/authorize?client_id=123").is_ok());
        for bad in [
            "http://discord.com/oauth2/authorize",
            "https://discord.com.evil.example/oauth2/authorize",
            "https://discord.com@evil.example/oauth2/authorize",
            "https://discord.com/other",
            "https://discord.com:999/oauth2/authorize",
        ] {
            assert!(authorization_url(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn resume_never_stores_cleartext() {
        let d = tempfile::tempdir().unwrap();
        let resume = Resume {
            url: "https://nexus.example".into(),
            device: format!("123.{}", "Z".repeat(48)),
        };
        let persisted = save(d.path(), &resume).unwrap();
        #[cfg(windows)]
        {
            assert!(persisted);
            let bytes = std::fs::read(path(d.path())).unwrap();
            assert!(!bytes
                .windows(resume.device.len())
                .any(|x| x == resume.device.as_bytes()));
            let loaded = load(d.path()).unwrap().unwrap();
            assert_eq!(loaded.device, resume.device);
            clear(d.path()).unwrap();
            assert!(load(d.path()).unwrap().is_none());
        }
        #[cfg(not(windows))]
        {
            assert!(!persisted);
            assert!(!path(d.path()).exists());
            assert!(load(d.path()).unwrap().is_none());
        }
    }
}
