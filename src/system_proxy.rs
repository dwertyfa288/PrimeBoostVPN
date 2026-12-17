use crate::paths;

const MARKER_FILE: &str = "proxy.active";

#[derive(serde::Serialize, serde::Deserialize)]
struct ProxyMarker {
    owner_pid: u32,
    port: u16,
    #[serde(default)]
    previous: Option<platform::Snapshot>,
}

fn marker_path() -> std::path::PathBuf {
    paths::data_dir().join(MARKER_FILE)
}

pub fn enable(port: u16) -> Result<(), String> {
    let owner_pid = std::process::id();
    let marker = ProxyMarker { owner_pid, port, previous: Some(platform::snapshot()?) };
    let raw = serde_json::to_vec(&marker).map_err(|error| error.to_string())?;
    std::fs::write(marker_path(), raw)
        .map_err(|error| format!("Не удалось сохранить состояние прокси: {error}"))?;
    if let Err(error) = platform::enable(port) {
        restore(&marker);
        return Err(error);
    }
    Ok(())
}

pub fn disable() {
    if let Some(marker) = read_marker() {
        restore(&marker);
    }
}

pub fn disable_owned(owner_pid: u32) {
    if let Some(marker) = read_marker().filter(|marker| marker.owner_pid == owner_pid) {
        restore(&marker);
    }
}

fn restore(marker: &ProxyMarker) {
    if platform::disable_if_ours(marker.port, marker.previous.as_ref()).is_ok() {
        let _ = std::fs::remove_file(marker_path());
    }
}

fn read_marker() -> Option<ProxyMarker> {
    let raw = std::fs::read(marker_path()).ok()?;
    if let Ok(marker) = serde_json::from_slice::<ProxyMarker>(&raw) {
        return Some(marker);
    }
    let port = String::from_utf8_lossy(&raw).trim().parse().ok()?;
    Some(ProxyMarker { owner_pid: 0, port, previous: None })
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Networking::WinInet::{
        INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
    };
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

    const SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    const BYPASS: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;<local>";

    fn proxy_server(port: u16) -> String {
        format!("http=127.0.0.1:{port};https=127.0.0.1:{port};socks=127.0.0.1:{port}")
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    pub struct Snapshot {
        enabled: Option<u32>,
        server: Option<String>,
        bypass: Option<String>,
    }

    pub fn snapshot() -> Result<Snapshot, String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(SETTINGS_KEY).map_err(|error| error.to_string())?;
        Ok(Snapshot {
            enabled: key.get_value("ProxyEnable").ok(),
            server: key.get_value("ProxyServer").ok(),
            bypass: key.get_value("ProxyOverride").ok(),
        })
    }

    pub fn enable(port: u16) -> Result<(), String> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(SETTINGS_KEY)
            .map_err(|error| format!("Не удалось открыть настройки прокси: {error}"))?;
        key.set_value("ProxyServer", &proxy_server(port))
            .and_then(|_| key.set_value("ProxyOverride", &BYPASS))
            .and_then(|_| key.set_value("ProxyEnable", &1u32))
            .map_err(|error| format!("Не удалось включить системный прокси: {error}"))?;
        refresh();
        Ok(())
    }

    fn restore_value<T: winreg::types::ToRegValue>(key: &RegKey, name: &str, value: Option<&T>) -> std::io::Result<()> {
        match value {
            Some(value) => key.set_value(name, value),
            None => match key.delete_value(name) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                result => result,
            },
        }
    }

    pub fn disable_if_ours(port: u16, previous: Option<&Snapshot>) -> std::io::Result<()> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)?;
        let current: String = key.get_value("ProxyServer").unwrap_or_default();
        if current != proxy_server(port) {
            return Ok(());
        }
        let legacy = Snapshot { enabled: Some(0), server: None, bypass: None };
        let previous = previous.unwrap_or(&legacy);
        restore_value(&key, "ProxyEnable", previous.enabled.as_ref())?;
        restore_value(&key, "ProxyOverride", previous.bypass.as_ref())?;
        restore_value(&key, "ProxyServer", previous.server.as_ref())?;
        refresh();
        Ok(())
    }

    fn refresh() {
        unsafe {
            InternetSetOptionW(std::ptr::null(), INTERNET_OPTION_SETTINGS_CHANGED, std::ptr::null(), 0);
            InternetSetOptionW(std::ptr::null(), INTERNET_OPTION_REFRESH, std::ptr::null(), 0);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::process::Command;

    pub type Snapshot = Vec<(String, String, String)>;
    const BASE: &str = "org.gnome.system.proxy";

    fn get(schema: &str, key: &str) -> std::io::Result<String> {
        let result = Command::new("gsettings").args(["get", schema, key]).output()?;
        if !result.status.success() {
            return Err(std::io::Error::other(format!("gsettings: {schema} {key}")));
        }
        Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
    }

    pub fn snapshot() -> Result<Snapshot, String> {
        let mut keys = vec![(BASE.to_owned(), "mode"), (BASE.to_owned(), "ignore-hosts")];
        for protocol in ["http", "https", "socks"] {
            let schema = format!("{BASE}.{protocol}");
            keys.extend([(schema.clone(), "host"), (schema, "port")]);
        }
        keys.into_iter().map(|(schema, key)| {
            let value = get(&schema, key).map_err(|error| error.to_string())?;
            Ok((schema, key.to_owned(), value))
        }).collect()
    }

    fn gsettings(args: &[&str]) -> bool {
        Command::new("gsettings")
            .args(args)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    pub fn enable(port: u16) -> Result<(), String> {
        let port = port.to_string();
        let mut ok = true;
        for scheme in ["http", "https", "socks"] {
            let schema = format!("org.gnome.system.proxy.{scheme}");
            ok &= gsettings(&["set", &schema, "host", "127.0.0.1"]);
            ok &= gsettings(&["set", &schema, "port", &port]);
        }
        ok &= gsettings(&[
            "set",
            "org.gnome.system.proxy",
            "ignore-hosts",
            "['localhost', '127.0.0.0/8', '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '::1']",
        ]);
        ok &= gsettings(&["set", "org.gnome.system.proxy", "mode", "manual"]);
        if ok {
            Ok(())
        } else {
            Err("Не удалось включить системный прокси через gsettings".into())
        }
    }

    pub fn disable_if_ours(port: u16, previous: Option<&Snapshot>) -> std::io::Result<()> {
        let current = get("org.gnome.system.proxy.http", "port")?;
        if current != port.to_string() {
            return Ok(());
        }
        let mut restored = true;
        if let Some(previous) = previous {
            // Restore the HTTP port last so an interrupted rollback can be retried.
            for (schema, key, value) in previous.iter().filter(|(schema, key, _)| !(schema.ends_with(".http") && key == "port")) {
                restored &= gsettings(&["set", schema, key, value]);
            }
            if restored && let Some((schema, key, value)) = previous.iter().find(|(schema, key, _)| schema.ends_with(".http") && key == "port") {
                restored = gsettings(&["set", schema, key, value]);
            }
        } else {
            restored = gsettings(&["set", BASE, "mode", "none"]);
        }
        restored.then_some(()).ok_or_else(|| std::io::Error::other("Не удалось восстановить системный прокси"))
    }
}
