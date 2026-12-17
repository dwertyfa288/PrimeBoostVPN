use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

#[derive(Serialize, Clone)]
pub struct ProcessEntry {
    pub name: String,
    pub display_name: String,
    pub path: String,
    pub pid: u32,
    pub pids: Vec<u32>,
    pub memory_usage: u64,
    pub total_memory_usage: u64,
    pub children: Vec<ProcessChild>,
    pub is_system: bool,
    pub icon: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct ProcessChild {
    pub name: String,
    pub path: String,
    pub pid: u32,
    pub pids: Vec<u32>,
    pub memory_usage: u64,
    pub is_system: bool,
    pub icon: Option<String>,
}

#[derive(Clone)]
struct RawProcess {
    pid: u32,
    parent_pid: Option<u32>,
    started_at: u64,
    name: String,
    path: String,
    app_stem: Option<String>,
    memory: u64,
    is_system: bool,
}

pub fn running() -> Vec<ProcessEntry> {
    let mut system = System::new_with_specifics(
        RefreshKind::new().with_processes(
            ProcessRefreshKind::new().with_exe(sysinfo::UpdateKind::Always),
        ),
    );
    system.refresh_processes(ProcessesToUpdate::All);
    let current_pid = std::process::id();
    let raw: Vec<RawProcess> = system
        .processes()
        .iter()
        .filter_map(|(pid, process)| {
            let id = pid.as_u32();
            if id == 0 || id == 4 || id == current_pid {
                return None;
            }
            let raw_name = process.name().to_string_lossy().trim().to_owned();
            if raw_name.is_empty() { return None; }
            let path = process
                .exe()
                .map(normalize_path)
                .or_else(|| process_path(id))
                .or_else(|| system_process_path(&raw_name))
                .unwrap_or_else(|| PathBuf::from(&raw_name));
            let name = path
                .file_name()
                .map(|part| part.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or(raw_name);
            if is_own_vpn_process(&name, &path) {
                return None;
            }
            Some(RawProcess {
                pid: id,
                parent_pid: process.parent().map(Pid::as_u32),
                started_at: process.start_time(),
                app_stem: app_stem(&path),
                is_system: is_system_process(&name, &path),
                name,
                path: path.to_string_lossy().into_owned(),
                memory: process.memory(),
            })
        })
        .collect();

    let pid_index: HashMap<u32, usize> = raw
        .iter()
        .enumerate()
        .map(|(index, process)| (process.pid, index))
        .collect();
    let mut group_keys: Vec<Option<String>> = raw
        .iter()
        .map(|process| process.app_stem.as_ref().map(|stem| format!("app:{stem}")))
        .collect();

    let parents: Vec<Option<usize>> = raw.iter().map(|process| {
        process.parent_pid.and_then(|pid| pid_index.get(&pid).copied())
            .filter(|&parent| raw[parent].pid != process.pid && raw[parent].started_at <= process.started_at)
    }).collect();

    // A protected process may only expose its executable name. Its own child
    // can still identify the package when the parent's binary is present there.
    let mut inferred = vec![None; raw.len()];
    let mut ambiguous = vec![false; raw.len()];
    for (index, &parent) in parents.iter().enumerate() {
        let Some(parent) = parent else { continue };
        let Some(key) = &group_keys[index] else { continue };
        if group_keys[parent].is_some() || Path::new(&raw[parent].path).is_absolute() || raw[parent].is_system {
            continue;
        }
        let child_path = Path::new(&raw[index].path);
        let Some(folder) = child_path.parent() else { continue };
        let name = Path::new(&raw[parent].name);
        if !child_path.is_absolute() || name.file_name() != Some(name.as_os_str()) || !folder.join(name).is_file() {
            continue;
        }
        if inferred[parent].as_ref().is_some_and(|existing| existing != key) {
            ambiguous[parent] = true;
        } else {
            inferred[parent] = Some(key.clone());
        }
    }
    for (index, key) in inferred.into_iter().enumerate() {
        if !ambiguous[index] && key.is_some() {
            group_keys[index] = key;
        }
    }

    // Apps installed in custom directories can seed a group from real parentage
    // when the parent and child run from the same directory.
    let same_installation = |child: &RawProcess, owner: &RawProcess| {
        let child_path = Path::new(&child.path);
        let owner_path = Path::new(&owner.path);
        let directory = owner_path.parent();
        !child.is_system && !owner.is_system
            && child_path.is_absolute() && owner_path.is_absolute()
            && child_path.parent() == directory
            && directory.is_some_and(|path| {
                !matches!(path.to_str(), Some("/bin" | "/sbin" | "/usr/bin" | "/usr/sbin" | "/usr/local/bin"))
                    && path.parent().is_some()
            })
    };
    for (index, &parent) in parents.iter().enumerate() {
        let Some(parent) = parent else { continue };
        if group_keys[index].is_some() || !same_installation(&raw[index], &raw[parent]) {
            continue;
        }
        let mut root = parent;
        for _ in 0..raw.len() {
            let Some(ancestor) = parents[root] else { break };
            if group_keys[root].is_some() || !same_installation(&raw[root], &raw[ancestor]) {
                break;
            }
            root = ancestor;
        }
        if group_keys[root].is_none() && raw[root].path != raw[index].path {
            group_keys[root] = Some(format!("path:{}", raw[root].path.to_lowercase()));
        }
    }

    // Follow chains of helpers to their package without a fixed depth limit.
    for _ in 0..raw.len() {
        let mut changed = false;
        for index in 0..raw.len() {
            if group_keys[index].is_some()
                || raw[index].is_system
                || is_standalone_browser(&raw[index].name)
            {
                continue;
            }
            let Some(parent) = parents[index] else {
                continue;
            };
            if let Some(key) = group_keys[parent].clone() {
                group_keys[index] = Some(key);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut groups: HashMap<String, Vec<RawProcess>> = HashMap::new();
    for (index, process) in raw.into_iter().enumerate() {
        let key = group_keys[index]
            .clone()
            .unwrap_or_else(|| format!("path:{}", process.path.to_lowercase()));
        groups.entry(key).or_default().push(process);
    }

    let mut result = Vec::with_capacity(groups.len());
    for (key, members) in groups {
        let Some(parent) = choose_parent(&key, &members).cloned() else { continue };
        let parent_path = parent.path.clone();
        let mut parent_pids = Vec::new();
        let mut parent_memory = 0u64;
        let mut children: HashMap<String, ProcessChild> = HashMap::new();

        for process in members {
            if process.path.eq_ignore_ascii_case(&parent_path) {
                parent_pids.push(process.pid);
                parent_memory = parent_memory.saturating_add(process.memory);
            } else {
                let entry = children
                    .entry(process.path.to_lowercase())
                    .or_insert_with(|| ProcessChild {
                        name: process.name.clone(),
                        path: process.path.clone(),
                        pid: process.pid,
                        pids: Vec::new(),
                        memory_usage: 0,
                        is_system: process.is_system,
                        icon: None,
                    });
                entry.pids.push(process.pid);
                entry.memory_usage = entry.memory_usage.saturating_add(process.memory);
                if process.pid < entry.pid {
                    entry.pid = process.pid;
                }
            }
        }
        parent_pids.sort_unstable();
        let mut children: Vec<ProcessChild> = children.into_values().collect();
        for child in &mut children {
            child.pids.sort_unstable();
            child.icon = crate::app_icons::get_app_icon(child.path.clone());
        }
        children.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let child_memory: u64 = children.iter().map(|child| child.memory_usage).sum();
        let icon = crate::app_icons::get_app_icon(parent_path.clone());
        for child in &mut children {
            if child.icon.is_none() {
                child.icon.clone_from(&icon);
            }
        }
        result.push(ProcessEntry {
            display_name: display_name(&parent.name),
            name: parent.name,
            path: parent_path,
            pid: parent.pid,
            pids: parent_pids,
            memory_usage: parent_memory,
            total_memory_usage: parent_memory.saturating_add(child_memory),
            children,
            is_system: parent.is_system,
            icon,
        });
    }

    result.sort_by(|a, b| match (a.is_system, b.is_system) {
        (false, true) => std::cmp::Ordering::Less,
        (true, false) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    result
}

fn choose_parent<'a>(key: &str, members: &'a [RawProcess]) -> Option<&'a RawProcess> {
    let stem = key.strip_prefix("app:");
    members.iter().max_by_key(|process| {
        let file_stem = Path::new(&process.path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mut score = 0i64;
        if stem == Some(file_stem.as_str()) {
            score += 500;
        } else if stem.is_some_and(|stem| file_stem.starts_with(stem)) {
            score += 150;
        }
        let name = process.name.to_lowercase();
        if ["software", "client", "launcher", "desktop", "main", "center", "control", "app", "ui", "gui"]
            .iter()
            .any(|hint| name.contains(hint))
        {
            score += 300;
        }
        if ["serv", "service", "srv", "svc", "daemon", "worker", "helper", "sidecar", "broker", "proxy", "renderer", "utility", "update", "elevation", "handler", "plugin", "agent", "crashpad", "conhost", "cmd", "powershell", "indexer", "accept", "ext", "host", "bridge"]
            .iter()
            .any(|hint| name.contains(hint))
        {
            score -= 400;
        }
        if crate::app_icons::get_app_icon(process.path.clone()).is_some() {
            score += 300;
        }
        if process.path.to_lowercase().contains(r"\plugins\") {
            score -= 200;
        }
        score + (process.memory / (1024 * 1024)) as i64
    })
}

fn normalize_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).replace('/', r"\"))
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

#[cfg(windows)]
fn process_path(pid: u32) -> Option<PathBuf> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 2048];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.ok().filter(|_| length > 0).map(|_| {
            normalize_path(Path::new(&String::from_utf16_lossy(&buffer[..length as usize])))
        })
    }
}

#[cfg(not(windows))]
fn process_path(_pid: u32) -> Option<PathBuf> { None }

fn is_own_vpn_process(name: &str, path: &Path) -> bool {
    let lower = name.to_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    if matches!(stem, "prime_vpn" | "prime-vpn" | "primeboost" | "prime-boost" | "primeboost-awg" | "primeboost-xray" | "roxy-boost" | "roxyboost" | "roxyvpn" | "roxy-vpn" | "roxyboost-core" | "sing-box" | "sing-box-x86_64-pc-windows-msvc" | "xray" | "awg" | "wireguard" | "wintun") {
        return true;
    }
    std::env::current_exe()
        .ok()
        .and_then(|current| current.parent().map(Path::to_path_buf))
        .zip(path.parent().map(Path::to_path_buf))
        .is_some_and(|(current, candidate)| current.to_string_lossy().eq_ignore_ascii_case(&candidate.to_string_lossy()))
}

fn is_system_process(name: &str, path: &Path) -> bool {
    let lower_path = path.to_string_lossy().to_lowercase();
    let lower_name = name.to_lowercase();
    let stem = lower_name.strip_suffix(".exe").unwrap_or(&lower_name);
    #[cfg(windows)]
    {
        lower_path.contains(r"\windows\") || matches!(stem,
            "explorer" | "svchost" | "dwm" | "csrss" | "smss" | "lsass" | "services" | "wininit" | "winlogon" |
            "taskhostw" | "sihost" | "ctfmon" | "runtimebroker" | "searchhost" | "searchindexer" |
            "startmenuexperiencehost" | "shellexperiencehost" | "applicationframehost" | "backgroundtaskhost" |
            "smartscreen" | "securityhealthservice" | "securityhealthsystray" | "spoolsv" | "audiodg" |
            "fontdrvhost" | "conhost" | "dllhost" | "wlanext" | "dashost" | "compattelrunner" |
            "textinputhost" | "widgets" | "phoneexperiencehost" | "crossdeviceresume" | "aggregatorhost" |
            "defenderaiplatformhost" | "defendersessionhelper" | "mousocoreworker" | "taskmgr" | "regedit" |
            "cmd" | "powershell" | "powershell_ise" | "pwsh" | "wsl" | "wslhost" | "system" | "ntoskrnl" |
            "igfxcuiservice" | "igfxtray" | "hkcmd" | "werfault" | "werfaultsecure" | "devicecen" |
            "wudfhost" | "unsecapp" | "lsasiso" | "certutil" | "vssvc" | "msiexec" | "rundll32")
    }
    #[cfg(target_os = "linux")]
    {
        (stem.starts_with('[') && stem.ends_with(']')) ||
        ["/usr/lib/systemd/", "/lib/systemd/", "/usr/libexec/", "/usr/sbin/", "/sbin/"]
            .iter().any(|prefix| lower_path.starts_with(prefix)) ||
        matches!(stem, "systemd" | "systemd-udevd" | "systemd-logind" | "systemd-resolved" | "systemd-journald" | "dbus-daemon" | "polkitd" | "cron" | "crond" | "rsyslogd" | "udevd" | "networkmanager")
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    { let _ = (lower_path, stem); false }
}

fn app_stem(path: &Path) -> Option<String> {
    let value = path.to_string_lossy().to_lowercase();
    #[cfg(windows)]
    {
        let file = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
        if file.starts_with("amdfend") || file.starts_with("atiesr") || file.starts_with("atiecl") { return Some("amd".into()); }
        if value.contains(r"\windows\") { return None; }
        for marker in [r"\steamapps\common\", r"\appdata\local\programs\", r"\appdata\roaming\"] {
            if let Some((_, rest)) = value.split_once(marker) {
                if let Some(folder) = rest.split('\\').next().filter(|folder| !folder.is_empty()) { return Some(folder.to_string()); }
            }
        }
        if let Some((_, rest)) = value.split_once(r"\appdata\local\") {
            let folder = rest.split('\\').next().unwrap_or_default();
            if !folder.is_empty() && !["temp", "packages", "microsoft"].contains(&folder) { return Some(folder.to_string()); }
        }
        if let Some((_, rest)) = value.split_once(r"\program files\windowsapps\") {
            if let Some(folder) = rest.split('\\').next() { return folder.split('_').next().map(str::to_string); }
        }
        for marker in [r"\program files (x86)\", r"\program files\"] {
            if let Some((_, rest)) = value.split_once(marker) {
                let parts: Vec<_> = rest.split('\\').filter(|part| !part.is_empty()).collect();
                if parts.is_empty() || ["common files", "windows defender"].contains(&parts[0]) { continue; }
                if ["amd", "ati"].contains(&parts[0]) { return Some("amd".into()); }
                let leaf = ["bin", "x64", "x86", "win64", "win32", "app", "application", "client", "core", "runtime"];
                return Some(if parts.len() >= 2 && !leaf.contains(&parts[1]) && !parts[1].ends_with(".exe") { parts[1] } else { parts[0] }.to_string());
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let parts: Vec<&str> = value.split('/').filter(|part| !part.is_empty()).collect();
        for marker in ["snap", "flatpak", "appimage"] {
            let marker_parts: Vec<&str> = marker.split('/').collect();
            if let Some(index) = parts.windows(marker_parts.len()).position(|window| window == marker_parts.as_slice()) {
                let offset = if marker == "flatpak" { 2 } else { 1 };
                if let Some(app) = parts.get(index + offset) { return Some((*app).to_string()); }
            }
        }
        for marker in ["usr/lib", "usr/lib64", "opt", "usr/local/lib", "usr/local/opt", ".local/share", ".local/opt", ".var/app"] {
            let marker_parts: Vec<&str> = marker.split('/').collect();
            if let Some(index) = parts.windows(marker_parts.len()).position(|window| window == marker_parts.as_slice()) {
                let mut app_index = index + marker_parts.len();
                if parts.get(app_index).is_some_and(|part| part.contains("linux-gnu") || part.starts_with("x86_64-") || part.starts_with("aarch64-")) { app_index += 1; }
                if let Some(app) = parts.get(app_index) {
                    if !["systemd", "polkit-1", "dbus-1", "girepository-1.0", "modules", "python3", "locale"].contains(app) { return Some((*app).to_string()); }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn system_process_path(name: &str) -> Option<PathBuf> {
    let filename = if name.to_lowercase().ends_with(".exe") { name.to_owned() } else { format!("{name}.exe") };
    let system = crate::paths::system32(&filename);
    let windows = system.parent()?.parent()?.join(&filename);
    [system, windows]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

#[cfg(not(windows))]
fn system_process_path(_name: &str) -> Option<PathBuf> { None }

fn is_standalone_browser(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe" | "zen.exe" | "chrome" | "msedge" | "firefox" | "brave" | "opera" | "vivaldi" | "zen")
}

fn display_name(name: &str) -> String {
    let stem = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name);
    if stem.contains(['-', '_', '.']) || stem.chars().any(|ch| ch.is_ascii_digit()) || stem.contains(' ') || stem.chars().all(|ch| ch.is_lowercase() || ch.is_uppercase()) {
        return stem.to_string();
    }
    let chars: Vec<char> = stem.chars().collect();
    let mut output = String::new();
    for (index, ch) in chars.iter().copied().enumerate() {
        if index > 0 && ch.is_uppercase() {
            let previous = chars[index - 1];
            let next_lower = chars.get(index + 1).is_some_and(|next| next.is_lowercase());
            if previous.is_lowercase() || (previous.is_uppercase() && next_lower) { output.push(' '); }
        }
        output.push(ch);
    }
    output
}
