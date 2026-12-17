//! Application Icon Extraction Command
//!
//! Extracts application icons as base64 data URLs for UI display.

use std::collections::HashMap;
use std::sync::Mutex;
use once_cell::sync::Lazy;


static ICON_CACHE: Lazy<Mutex<HashMap<String, Option<String>>>> = Lazy::new(|| Mutex::new(HashMap::new()));

pub fn get_app_icon(path: String) -> Option<String> {
    let mut cache = ICON_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = cache.get(&path) {
        return cached.clone();
    }

    let result = extract_icon(&path);
    cache.insert(path, result.clone());
    result
}

#[cfg(target_os = "windows")]
fn extract_icon(target: &str) -> Option<String> {
    extract_icon_windows(target)
}

#[cfg(not(target_os = "windows"))]
fn extract_icon(target: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        return extract_icon_linux(target);
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = target;
        None
    }
}

#[cfg(target_os = "linux")]
fn extract_icon_linux(target: &str) -> Option<String> {
    use base64::Engine;
    use std::path::{Path, PathBuf};

    let target_path = Path::new(target);
    let executable = target_path.file_name()?.to_string_lossy().to_lowercase();
    static DESKTOP_ICONS: Lazy<HashMap<String, String>> = Lazy::new(|| {
        use std::path::PathBuf;
        let mut dirs = vec![PathBuf::from("/usr/share/applications"), PathBuf::from("/usr/local/share/applications"), PathBuf::from("/var/lib/flatpak/exports/share/applications")];
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".local/share/applications"));
            dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
        }
        if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") { dirs.push(PathBuf::from(data_home).join("applications")); }
        let mut map = HashMap::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") { continue }
                let Ok(contents) = std::fs::read_to_string(path) else { continue };
                let mut in_entry = false;
                let mut command_name = None;
                let mut icon = None;
                for raw_line in contents.lines() {
                    let line = raw_line.trim();
                    if line.starts_with('[') { in_entry = line == "[Desktop Entry]"; continue; }
                    if !in_entry || line.starts_with('#') { continue }
                    if let Some(value) = line.strip_prefix("Exec=") {
                        let command = value.trim().trim_start_matches("env ");
                        let command = command.split_whitespace().next().unwrap_or("").trim_matches('"');
                        command_name = Some(Path::new(command).file_name().and_then(|v| v.to_str()).unwrap_or(command).to_lowercase());
                    } else if let Some(value) = line.strip_prefix("Icon=") { icon = Some(value.trim().to_string()); }
                }
                if let (Some(command), Some(icon)) = (command_name, icon) {
                    let aliases: &[&str] = match command.as_str() {
                        "google-chrome" | "google-chrome-stable" => &["chrome", "google-chrome"],
                        "chromium-browser" => &["chromium"],
                        "brave-browser" => &["brave"],
                        "firefox-esr" => &["firefox"],
                        "microsoft-edge-stable" => &["msedge", "microsoft-edge"],
                        _ => &[],
                    };
                    for alias in aliases { map.entry((*alias).to_string()).or_insert_with(|| icon.clone()); }
                    map.entry(command).or_insert(icon);
                }
            }
        }
        map
    });
    let mut icon_names = DESKTOP_ICONS.get(&executable).cloned().into_iter().collect::<Vec<_>>();

    if let Some(filename) = target_path.file_name().and_then(|f| f.to_str()) {
        icon_names.push(filename.trim_end_matches(".bin").trim_end_matches(".exe").to_string());
        if let Some(stem) = target_path.file_stem().and_then(|f| f.to_str()) { icon_names.push(stem.to_string()); }
    }

    let mut icon_dirs = vec![PathBuf::from("/usr/share/pixmaps"), PathBuf::from("/usr/local/share/pixmaps")];
    let mut data_dirs = vec![PathBuf::from("/usr/share"), PathBuf::from("/usr/local/share")];
    if let Some(home) = dirs::home_dir() {
        icon_dirs.push(home.join(".local/share/pixmaps"));
        data_dirs.push(home.join(".local/share"));
    }
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") { data_dirs.push(PathBuf::from(data_home)); }
    if let Some(data_dirs_env) = std::env::var_os("XDG_DATA_DIRS") {
        data_dirs.extend(std::env::split_paths(&data_dirs_env));
    }

    for name in icon_names {
        let icon_path = Path::new(&name);
        let mut candidates = Vec::new();
        if icon_path.is_absolute() { candidates.push(icon_path.to_path_buf()); }
        else {
            for base in &icon_dirs { candidates.push(base.join(&name)); }
            for data in &data_dirs {
                for theme in ["hicolor", "Adwaita", "breeze", ""] {
                    let theme_root = if theme.is_empty() { data.join("icons") } else { data.join("icons").join(theme) };
                    for size in ["256x256", "128x128", "96x96", "scalable", "64x64", "48x48", "32x32", "24x24", "22x22", "16x16"] {
                        candidates.push(theme_root.join(size).join("apps").join(&name));
                    }
                }
            }
        }
        for candidate in candidates {
            let candidates_with_ext = if candidate.extension().is_some() { vec![candidate] } else {
                ["png", "svg", "xpm"].into_iter().map(|ext| candidate.with_extension(ext)).collect()
            };
            for file in candidates_with_ext {
                let Ok(bytes) = std::fs::read(&file) else { continue };
                let mime = match file.extension().and_then(|e| e.to_str()) {
                    Some("png") => "image/png",
                    Some("svg") => "image/svg+xml",
                    Some("xpm") => "image/x-xpixmap",
                    _ => continue,
                };
                return Some(format!("data:{};base64,{}", mime, base64::engine::general_purpose::STANDARD.encode(bytes)));
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn extract_icon_windows(target: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    let resolved_path = resolve_target_path(target);
    let target_path = resolved_path.as_deref().unwrap_or(target);

    let wide: Vec<u16> = OsStr::new(target_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut hicon: Option<HICON> = None;

    // Only extract icons from files that explicitly have their own icon resources
    unsafe {
        let mut large_icon = HICON::default();
        let mut small_icon = HICON::default();
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            Some(&mut large_icon),
            Some(&mut small_icon),
            1,
        );

        if count > 0 {
            if !large_icon.is_invalid() {
                if !small_icon.is_invalid() {
                    let _ = DestroyIcon(small_icon);
                }
                hicon = Some(large_icon);
            } else if !small_icon.is_invalid() {
                hicon = Some(small_icon);
            }
        }
    }

    let hicon = hicon?;

    unsafe {
        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }

        let _cleanup_hicon = scopeguard(|| {
            let _ = DestroyIcon(hicon);
        });

        let hbm_color = icon_info.hbmColor;
        let hbm_mask = icon_info.hbmMask;

        if hbm_color.is_invalid() {
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            return None;
        }

        let mut bm = BITMAP::default();
        let res = GetObjectW(
            HGDIOBJ(hbm_color.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        );

        if res == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            return None;
        }

        let width = bm.bmWidth;
        let height = bm.bmHeight.abs();

        let hdc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // negative = top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let lines = GetDIBits(
            hdc,
            hbm_color,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        if lines == 0 {
            let _ = DeleteDC(hdc);
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            if !hbm_mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
            }
            return None;
        }

        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);

        if has_alpha {
            // Swap B and R for RGBA
            for chunk in pixels.chunks_exact_mut(4) {
                chunk.swap(0, 2);
            }
        } else if !hbm_mask.is_invalid() {
            // Use mask for transparency
            let mut mask_bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut mask_pixels = vec![0u8; (width * height * 4) as usize];
            let mask_lines = GetDIBits(
                hdc,
                hbm_mask,
                0,
                height as u32,
                Some(mask_pixels.as_mut_ptr() as *mut _),
                &mut mask_bmi,
                DIB_RGB_COLORS,
            );

            for (chunk, mask) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                chunk.swap(0, 2);
                if mask_lines > 0 {
                    chunk[3] = if mask[0] == 0 { 255 } else { 0 };
                } else {
                    chunk[3] = 255;
                }
            }
        } else {
            for chunk in pixels.chunks_exact_mut(4) {
                chunk.swap(0, 2);
                chunk[3] = 255;
            }
        }

        let _ = DeleteDC(hdc);
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        if !hbm_mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        }

        rgba_to_png_data_url(width as u32, height as u32, &pixels)
    }
}

#[cfg(target_os = "windows")]
fn scopeguard<F: FnOnce()>(f: F) -> ScopeGuard<F> {
    ScopeGuard(Some(f))
}

#[cfg(target_os = "windows")]
struct ScopeGuard<F: FnOnce()>(Option<F>);

#[cfg(target_os = "windows")]
impl<F: FnOnce()> Drop for ScopeGuard<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

#[cfg(target_os = "windows")]
fn resolve_target_path(target: &str) -> Option<String> {
    use std::path::Path;
    let clean = target.trim().trim_matches('"').trim_matches('\'').trim();
    if clean.is_empty() {
        return None;
    }

    let p = Path::new(clean);
    if p.is_file() {
        return Some(clean.to_string());
    }

    let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or(clean);
    let target_file_name = file_name.to_lowercase();
    let target_file_name_exe = if target_file_name.ends_with(".exe") {
        target_file_name.clone()
    } else {
        format!("{}.exe", target_file_name)
    };

    // Check Windows directory and System32 directly
    if let Ok(windir) = std::env::var("WINDIR") {
        let windir_path = Path::new(&windir);
        let candidate_win = windir_path.join(&target_file_name_exe);
        if candidate_win.is_file() {
            return Some(candidate_win.to_string_lossy().into_owned());
        }
        let candidate_sys32 = windir_path.join("System32").join(&target_file_name_exe);
        if candidate_sys32.is_file() {
            return Some(candidate_sys32.to_string_lossy().into_owned());
        }
    }

    // Try finding via running processes
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All);

    for (_, proc) in sys.processes() {
        if let Some(exe) = proc.exe() {
            if exe.is_file() {
                let name = proc.name().to_string_lossy().to_lowercase();
                let exe_name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
                if name == target_file_name || name == target_file_name_exe || exe_name == target_file_name || exe_name == target_file_name_exe {
                    return Some(exe.to_string_lossy().into_owned());
                }
            }
        }
    }

    // Try Windows App Paths in Registry
    if let Some(path) = check_registry_app_paths(&target_file_name_exe) {
        return Some(path);
    }
    if target_file_name != target_file_name_exe {
        if let Some(path) = check_registry_app_paths(&target_file_name) {
            return Some(path);
        }
    }

    // Try PATH environment variable
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(&target_file_name_exe);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn check_registry_app_paths(exe_name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;

    let subkey = format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{}", exe_name);
    let wide_key: Vec<u16> = OsStr::new(&subkey).encode_wide().chain(std::iter::once(0)).collect();

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(wide_key.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() {
                let mut data_type = REG_VALUE_TYPE::default();
                let mut data_len = 0u32;
                // Query size
                if RegQueryValueExW(hkey, PCWSTR::null(), None, Some(&mut data_type), None, Some(&mut data_len)).is_ok() && data_len > 0 {
                    let mut buffer = vec![0u8; data_len as usize];
                    if RegQueryValueExW(hkey, PCWSTR::null(), None, Some(&mut data_type), Some(buffer.as_mut_ptr()), Some(&mut data_len)).is_ok() {
                        let _ = RegCloseKey(hkey);
                        if data_type == REG_SZ || data_type == REG_EXPAND_SZ {
                            let u16_slice = std::slice::from_raw_parts(buffer.as_ptr() as *const u16, data_len as usize / 2);
                            let path = String::from_utf16_lossy(u16_slice).trim_matches('\0').trim_matches('"').to_string();
                            if std::path::Path::new(&path).is_file() {
                                return Some(path);
                            }
                        }
                    }
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn rgba_to_png_data_url(width: u32, height: u32, rgba_pixels: &[u8]) -> Option<String> {
    use base64::prelude::*;

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba_pixels).ok()?;
    }

    let b64 = BASE64_STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{}", b64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "windows")]
    fn test_extract_icon_cmd() {
        let icon = extract_icon("cmd.exe");
        println!("cmd.exe icon: {:?}", icon.as_ref().map(|s| &s[..30]));
        assert!(icon.is_some(), "Should find icon for cmd.exe");
        let data = icon.unwrap();
        assert!(data.starts_with("data:image/png;base64,"));

        let icon_no_ext = extract_icon("cmd");
        assert!(icon_no_ext.is_some(), "Should find icon for 'cmd' without .exe");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_extract_icon_notepad() {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let notepad_path = format!("{}\\notepad.exe", sys_root);
        let icon = extract_icon(&notepad_path);
        println!("notepad icon: {:?}", icon.as_ref().map(|s| &s[..30]));
        assert!(icon.is_some(), "Should find icon for notepad.exe");
        let data = icon.unwrap();
        assert!(data.starts_with("data:image/png;base64,"));
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_check_lyrebird() {
        let lyrebird_path = "C:\\Users\\kiril\\AppData\\Roaming\\com.f1zzen.zust\\tor-expert-bundle\\tor\\pluggable_transports\\lyrebird.exe";
        if std::path::Path::new(lyrebird_path).is_file() {
            let icon = extract_icon(lyrebird_path);
            assert!(icon.is_none(), "lyrebird has no custom icon resource, should return None to use orange fallback");
        }
    }
}


