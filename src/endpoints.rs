use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const SEALED: &[u8] = include_bytes!("../endpoints.dat");
const SEED: &[u8] = b"primeboost-astra-endpoints/1";
pub(crate) const BACKUP_SITE_URL: &str = "https://roxyvpn.ru";

pub fn google_auth_url(hash: &str) -> String {
    format!("{BACKUP_SITE_URL}/auth/google?app_hash={hash}")
}

pub fn google_auth_status_url(hash: &str) -> String {
    format!("{BACKUP_SITE_URL}/api/auth/desktop-auth/{hash}")
}

#[derive(Deserialize)]
struct Endpoints {
    site_url: String,
    site_api: String,
}

static ENDPOINTS: OnceLock<Endpoints> = OnceLock::new();
static USING_BACKUP: AtomicBool = AtomicBool::new(false);

pub(crate) fn primary_site_url() -> &'static str {
    &endpoints().site_url
}

pub fn site_url() -> &'static str {
    if USING_BACKUP.load(Ordering::Relaxed) {
        BACKUP_SITE_URL
    } else {
        primary_site_url()
    }
}

pub fn site_api() -> &'static str {
    if USING_BACKUP.load(Ordering::Relaxed) {
        "https://roxyvpn.ru/api"
    } else {
        &endpoints().site_api
    }
}

pub fn set_active_domain(url: &reqwest::Url) {
    match url.host_str() {
        Some("vpn.sphereprime.ru") => USING_BACKUP.store(false, Ordering::Relaxed),
        Some("roxyvpn.ru") => USING_BACKUP.store(true, Ordering::Relaxed),
        _ => {}
    }
}

pub(crate) fn alternate_api_url(url: &reqwest::Url) -> Option<reqwest::Url> {
    let target = match url.host_str()? {
        "vpn.sphereprime.ru" => "roxyvpn.ru",
        "roxyvpn.ru" => "vpn.sphereprime.ru",
        _ => return None,
    };
    let mut alternate = url.clone();
    alternate.set_host(Some(target)).ok()?;
    Some(alternate)
}

fn unseal(data: &[u8]) -> Vec<u8> {
    data.chunks(32)
        .enumerate()
        .flat_map(|(index, chunk)| {
            let mut hasher = Sha256::new();
            hasher.update(SEED);
            hasher.update((index as u64).to_le_bytes());
            let block = hasher.finalize();
            chunk.iter().zip(block).map(|(byte, key)| byte ^ key).collect::<Vec<_>>()
        })
        .collect()
}

fn endpoints() -> &'static Endpoints {
    ENDPOINTS.get_or_init(|| {
        serde_json::from_slice(&unseal(SEALED)).expect("endpoints.dat is invalid; run scripts/seal-endpoints.py")
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn sealed_endpoints_decode() {
        assert!(super::site_api().starts_with(super::site_url()));
    }

    #[test]
    fn google_auth_url_uses_backup_domain() {
        assert_eq!(super::google_auth_url("desktop_test"), "https://roxyvpn.ru/auth/google?app_hash=desktop_test");
    }

    #[test]
    fn google_auth_status_url_uses_backup_api() {
        assert_eq!(super::google_auth_status_url("desktop_test"), "https://roxyvpn.ru/api/auth/desktop-auth/desktop_test");
    }

    #[test]
    fn alternate_api_url_preserves_api_path_and_query() {
        let primary = reqwest::Url::parse("https://vpn.sphereprime.ru/api/vpn/connect?location=ru").unwrap();
        let backup = super::alternate_api_url(&primary).unwrap();
        assert_eq!(backup.as_str(), "https://roxyvpn.ru/api/vpn/connect?location=ru");

        let backup = reqwest::Url::parse("https://roxyvpn.ru/api/auth/me").unwrap();
        let primary = super::alternate_api_url(&backup).unwrap();
        assert_eq!(primary.as_str(), "https://vpn.sphereprime.ru/api/auth/me");
    }
}
