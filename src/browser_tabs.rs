use serde::{Deserialize, Serialize};
#[cfg(target_os = "windows")]
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserTabInfo {
    pub browser_name: String,
    pub browser_path: Option<String>,
    pub window_title: String,
    pub url: String,
    pub domain: String,
    pub icon: Option<String>,
    pub pid: u32,
    #[serde(default)]
    pub tab_key: Option<String>,
}
pub fn normalize_domain(input: &str) -> Option<String> {
    let mut val = input.trim().to_lowercase();
    if val.is_empty() {
        return None;
    }

    // Strip scheme
    if let Some(pos) = val.find("://") {
        val = val[pos + 3..].to_string();
    }

    // Strip path, query, fragment
    if let Some(pos) = val.find(|c| c == '/' || c == '?' || c == '#') {
        val = val[..pos].to_string();
    }

    // Strip wildcard / dot prefix
    val = val.trim_start_matches('*').trim_start_matches('.').to_string();

    // Strip leading www.
    if val.starts_with("www.") {
        val = val[4..].to_string();
    }

    // Strip port
    if let Some(colon_pos) = val.rfind(':') {
        if val[colon_pos + 1..].chars().all(|c| c.is_ascii_digit()) {
            val = val[..colon_pos].to_string();
        }
    }

    val = val.trim_end_matches('.').to_string();

    if val.is_empty() || val.contains(' ') || !val.contains('.') {
        return None;
    }

    Some(val)
}

#[cfg(target_os = "windows")]
mod win_tab_scanner {
    use super::*;
    use std::path::Path;
    use windows::core::Interface;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationSelectionItemPattern,
        IUIAutomationTreeWalker, IUIAutomationValuePattern, TreeScope_Descendants,
        UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
        UIA_SelectionItemPatternId, UIA_TabItemControlTypeId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct WindowCandidate {
        hwnd: HWND,
        pid: u32,
        title: String,
        exe_path: Option<String>,
        browser_name: String,
    }

    fn is_browser_executable(exe_name: &str, exe_path: Option<&str>) -> bool {
        let lower = exe_name.to_lowercase();
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
        if stem == "browser" {
            return true;
        }
        if let Some(p) = exe_path {
            let p_lower = p.to_lowercase();
            if p_lower.contains("yandexbrowser") || p_lower.contains("yandex\\browser") {
                return true;
            }
        }
        matches!(
            stem,
            "chrome"
                | "msedge"
                | "firefox"
                | "brave"
                | "opera"
                | "opera_gx"
                | "vivaldi"
                | "zen"
                | "waterfox"
                | "librewolf"
                | "arc"
                | "tor"
                | "yandex"
                | "thorium"
                | "sidekick"
                | "wave"
                | "chromium"
        )
    }

    fn clean_browser_display_name(exe_name: &str, _exe_path: Option<&str>) -> String {
        let lower = exe_name.to_lowercase();
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
        if stem == "browser" {
            return "Yandex Browser".to_string();
        }
        match stem {
            "chrome" => "Google Chrome".to_string(),
            "msedge" => "Microsoft Edge".to_string(),
            "firefox" => "Mozilla Firefox".to_string(),
            "brave" => "Brave".to_string(),
            "opera" => "Opera".to_string(),
            "opera_gx" => "Opera GX".to_string(),
            "vivaldi" => "Vivaldi".to_string(),
            "zen" => "Zen Browser".to_string(),
            "waterfox" => "Waterfox".to_string(),
            "librewolf" => "LibreWolf".to_string(),
            "arc" => "Arc".to_string(),
            "tor" => "Tor Browser".to_string(),
            "yandex" => "Yandex Browser".to_string(),
            _ => {
                let mut c = stem.chars();
                match c.next() {
                    None => String::new(),
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                }
            }
        }
    }

    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<WindowCandidate>);

        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return BOOL(1);
        }

        let mut title_buf = vec![0u16; (len + 1) as usize];
        let actual_len = GetWindowTextW(hwnd, &mut title_buf);
        if actual_len == 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..actual_len as usize])
            .trim()
            .to_string();

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }

        let mut exe_path: Option<String> = None;
        let mut exe_name = String::new();

        if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            if QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_FORMAT(0),
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok()
                && size > 0
            {
                let path_str = String::from_utf16_lossy(&buf[..size as usize]);
                let p = Path::new(&path_str);
                if let Some(file_name) = p.file_name() {
                    exe_name = file_name.to_string_lossy().to_string();
                }
                exe_path = Some(path_str);
            }
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        }

        if !exe_name.is_empty() && is_browser_executable(&exe_name, exe_path.as_deref()) {
            let browser_name = clean_browser_display_name(&exe_name, exe_path.as_deref());
            list.push(WindowCandidate {
                hwnd,
                pid,
                title,
                exe_path,
                browser_name,
            });
        }

        BOOL(1)
    }

    pub fn clean_tab_name(raw_title: &str) -> String {
        let mut title = raw_title.trim().to_string();

        if let Some(pos) = title.find("Использование памяти") {
            let slice = &title[..pos];
            let clean_pos = slice.rfind(|c: char| c == '–' || c == '—' || c == '-').unwrap_or(pos);
            title = title[..clean_pos].trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}' || c == '–' || c == '—' || c == '-').to_string();
        } else if let Some(pos) = title.find("Memory usage") {
            let slice = &title[..pos];
            let clean_pos = slice.rfind(|c: char| c == '–' || c == '—' || c == '-').unwrap_or(pos);
            title = title[..clean_pos].trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}' || c == '–' || c == '—' || c == '-').to_string();
        }

        if title.ends_with(" - Закрыть вкладку") {
            title = title.trim_end_matches(" - Закрыть вкладку").trim().to_string();
        } else if title.ends_with(" - Close tab") {
            title = title.trim_end_matches(" - Close tab").trim().to_string();
        }

        if title.starts_with("Вкладка: ") {
            title = title["Вкладка: ".len()..].trim().to_string();
        } else if title.starts_with("Tab: ") {
            title = title["Tab: ".len()..].trim().to_string();
        }

        title
    }

    fn transliterate_or_ascii(input: &str) -> String {
        let mut out = String::new();
        for c in input.chars() {
            let lower = c.to_lowercase().next().unwrap_or(c);
            match lower {
                'а' => out.push('a'),
                'б' => out.push('b'),
                'в' => out.push('v'),
                'г' => out.push('g'),
                'д' => out.push('d'),
                'е' | 'ё' => out.push('e'),
                'ж' => out.push_str("zh"),
                'з' => out.push('z'),
                'и' | 'й' => out.push('i'),
                'к' => out.push('k'),
                'л' => out.push('l'),
                'м' => out.push('m'),
                'н' => out.push('n'),
                'о' => out.push('o'),
                'п' => out.push('p'),
                'р' => out.push('r'),
                'с' => out.push('s'),
                'т' => out.push('t'),
                'у' => out.push('u'),
                'ф' => out.push('f'),
                'х' => out.push('h'),
                'ц' => out.push_str("ts"),
                'ч' => out.push_str("ch"),
                'ш' => out.push_str("sh"),
                'щ' => out.push_str("sch"),
                'ъ' | 'ь' => {},
                'ы' => out.push('y'),
                'э' => out.push('e'),
                'ю' => out.push_str("yu"),
                'я' => out.push_str("ya"),
                c if c.is_ascii_alphanumeric() || c == '-' => out.push(c),
                _ => {},
            }
        }
        out
    }

    pub fn infer_domain_from_title(title: &str) -> Option<String> {
        let lower = title.to_lowercase();

        // 1. Comprehensive service / platform catalog
        if lower.contains("deepseek") { return Some("chat.deepseek.com".to_string()); }
        if lower.contains("tooken") { return Some("tooken.club".to_string()); }
        if lower.contains("дзен") || lower.contains("dzen") { return Some("dzen.ru".to_string()); }
        if lower.contains("gmail") { return Some("mail.google.com".to_string()); }
        if lower.contains("youtube") || lower.contains("ютуб") { return Some("youtube.com".to_string()); }
        if lower.contains("discord") || lower.contains("дискорд") { return Some("discord.com".to_string()); }
        if lower.contains("github") { return Some("github.com".to_string()); }
        if lower.contains("gitlab") { return Some("gitlab.com".to_string()); }
        if lower.contains("twitch") || lower.contains("твич") { return Some("twitch.tv".to_string()); }
        if lower.contains("steam") || lower.contains("стим") { return Some("steampowered.com".to_string()); }
        if lower.contains("telegram") || lower.contains("телеграм") { return Some("telegram.org".to_string()); }
        if lower.contains("vk") || lower.contains("вконтакте") { return Some("vk.com".to_string()); }
        if lower.contains("yandex") || lower.contains("яндекс") { return Some("yandex.ru".to_string()); }
        if lower.contains("google") || lower.contains("гугл") { return Some("google.com".to_string()); }
        if lower.contains("kinopoisk") || lower.contains("кинопоиск") { return Some("kinopoisk.ru".to_string()); }
        if lower.contains("rutube") || lower.contains("рутуб") { return Some("rutube.ru".to_string()); }
        if lower.contains("spotify") || lower.contains("спотифай") { return Some("spotify.com".to_string()); }
        if lower.contains("reddit") || lower.contains("реддит") { return Some("reddit.com".to_string()); }
        if lower.contains("wikipedia") || lower.contains("википедия") { return Some("wikipedia.org".to_string()); }
        if lower.contains("habr") || lower.contains("хабр") { return Some("habr.com".to_string()); }
        if lower.contains("pikabu") || lower.contains("пикабу") { return Some("pikabu.ru".to_string()); }
        if lower.contains("wildberries") || lower.contains("вайлдберриз") { return Some("wildberries.ru".to_string()); }
        if lower.contains("ozon") || lower.contains("озон") { return Some("ozon.ru".to_string()); }
        if lower.contains("aliexpress") || lower.contains("алиэкспресс") { return Some("aliexpress.com".to_string()); }
        if lower.contains("avito") || lower.contains("авито") { return Some("avito.ru".to_string()); }
        if lower.contains("chatgpt") || lower.contains("openai") { return Some("chatgpt.com".to_string()); }
        if lower.contains("claude") || lower.contains("anthropic") { return Some("claude.ai".to_string()); }
        if lower.contains("twitter") || lower.contains("твиттер") { return Some("x.com".to_string()); }
        if lower.contains("instagram") || lower.contains("инстаграм") { return Some("instagram.com".to_string()); }
        if lower.contains("tiktok") || lower.contains("тикток") { return Some("tiktok.com".to_string()); }
        if lower.contains("netflix") || lower.contains("нетфликс") { return Some("netflix.com".to_string()); }
        if lower.contains("roblox") || lower.contains("роблокс") { return Some("roblox.com".to_string()); }
        if lower.contains("notion") { return Some("notion.so".to_string()); }
        if lower.contains("figma") { return Some("figma.com".to_string()); }
        if lower.contains("stackoverflow") { return Some("stackoverflow.com".to_string()); }
        if lower.contains("citilink") || lower.contains("ситилинк") { return Some("citilink.ru".to_string()); }
        if lower.contains("dns-shop") || lower.contains("днс") { return Some("dns-shop.ru".to_string()); }
        if lower.contains("mvideo") || lower.contains("мвидео") { return Some("mvideo.ru".to_string()); }
        if lower.contains("eldorado") || lower.contains("эльдорадо") { return Some("eldorado.ru".to_string()); }
        if lower.contains("megamarket") || lower.contains("мегамаркет") { return Some("megamarket.ru".to_string()); }
        if lower.contains("cian") || lower.contains("циан") { return Some("cian.ru".to_string()); }
        if lower.contains("auto.ru") || lower.contains("авто.ру") { return Some("auto.ru".to_string()); }
        if lower.contains("hh.ru") || lower.contains("хх.ру") { return Some("hh.ru".to_string()); }
        if lower.contains("2gis") || lower.contains("2гис") { return Some("2gis.ru".to_string()); }
        if lower.contains("rbc") || lower.contains("рбк") { return Some("rbc.ru".to_string()); }
        if lower.contains("lenta") || lower.contains("лента") { return Some("lenta.ru".to_string()); }
        if lower.contains("ria") || lower.contains("риа") { return Some("ria.ru".to_string()); }
        if lower.contains("tass") || lower.contains("тасс") { return Some("tass.ru".to_string()); }
        if lower.contains("kommersant") || lower.contains("коммерсант") { return Some("kommersant.ru".to_string()); }
        if lower.contains("сбер") || lower.contains("sber") { return Some("sberbank.ru".to_string()); }
        if lower.contains("тинькофф") || lower.contains("т-банк") || lower.contains("tbank") { return Some("tbank.ru".to_string()); }
        if lower.contains("втб") || lower.contains("vtb") { return Some("vtb.ru".to_string()); }
        if lower.contains("госуслуги") || lower.contains("gosuslugi") { return Some("gosuslugi.ru".to_string()); }
        if lower.contains("рутрекер") || lower.contains("rutracker") { return Some("rutracker.org".to_string()); }
        if lower.contains("4pda") || lower.contains("4пда") { return Some("4pda.to".to_string()); }
        if lower.contains("киного") || lower.contains("kinogo") { return Some("kinogo.inc".to_string()); }
        if lower.contains("лордфильм") || lower.contains("lordfilm") { return Some("lordfilm.cx".to_string()); }
        if lower.contains("хдрезка") || lower.contains("hdrezka") || lower.contains("rezka") { return Some("hdrezka.me".to_string()); }
        if lower.contains("анимего") || lower.contains("animego") { return Some("animego.org".to_string()); }
        if lower.contains("джутсу") || lower.contains("jut.su") { return Some("jut.su".to_string()); }
        if lower.contains("speedtest") || lower.contains("спидтест") { return Some("speedtest.net".to_string()); }
        if lower.contains("2ip") { return Some("2ip.ru".to_string()); }
        if lower.contains("epic games") || lower.contains("epicgames") { return Some("epicgames.com".to_string()); }
        if lower.contains("kick.com") || lower.contains("кик") { return Some("kick.com".to_string()); }
        if lower.contains("dtf") || lower.contains("дтф") { return Some("dtf.ru".to_string()); }
        if lower.contains("vc.ru") { return Some("vc.ru".to_string()); }
        if lower.contains("stopgame") || lower.contains("стопгейм") { return Some("stopgame.ru".to_string()); }
        if lower.contains("playground") || lower.contains("плейграунд") { return Some("playground.ru".to_string()); }
        if lower.contains("gismeteo") || lower.contains("гисметео") { return Some("gismeteo.ru".to_string()); }

        // 2. Explicit domain in title (e.g. "chat.deepseek.com", "101ip.ru", "github.com", "tooken.club")
        for token in title.split(|c: char| c.is_whitespace() || c == '|' || c == '—' || c == '-' || c == '/' || c == '(' || c == ')' || c == '[' || c == ']' || c == '<' || c == '>' || c == ',' || c == ';' || c == '"' || c == '\'') {
            let mut clean_token = token.trim_matches(|c: char| !c.is_alphanumeric() && c != '.' && c != '-');
            if let Some(at_pos) = clean_token.find('@') {
                clean_token = &clean_token[at_pos + 1..];
            }
            if clean_token.contains('.') && !clean_token.starts_with('.') && !clean_token.ends_with('.') {
                if let Some(norm) = normalize_domain(clean_token) {
                    return Some(norm);
                }
            }
        }

        // 3. Fallback: extract last segment like "Page | Service" -> "service.com" or "service.ru"
        let candidate = if let Some(pos) = title.rfind('|') {
            title[pos + 1..].trim()
        } else if let Some(pos) = title.rfind(" — ") {
            title[pos + " — ".len()..].trim()
        } else if let Some(pos) = title.rfind(" - ") {
            title[pos + " - ".len()..].trim()
        } else {
            title.trim()
        };

        let slug = transliterate_or_ascii(candidate);
        if !slug.is_empty() && slug.len() <= 32 {
            let is_cyrillic = candidate.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
            let tld = if is_cyrillic { "ru" } else { "com" };
            return Some(format!("{}.{}", slug, tld));
        }

        None
    }

    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe fn collect_tab_items(
        walker: &IUIAutomationTreeWalker,
        element: &IUIAutomationElement,
        depth: usize,
        items: &mut Vec<IUIAutomationElement>,
    ) {
        if depth > 18 || items.len() >= 250 {
            return;
        }

        if let Ok(ct) = element.CurrentControlType() {
            if ct == UIA_TabItemControlTypeId {
                items.push(element.clone());
                return;
            }
            if ct == UIA_DocumentControlTypeId {
                return;
            }
        }

        if let Ok(mut child) = walker.GetFirstChildElement(element) {
            loop {
                collect_tab_items(walker, &child, depth + 1, items);
                match walker.GetNextSiblingElement(&child) {
                    Ok(next) => child = next,
                    Err(_) => break,
                }
            }
        }
    }

    pub fn clean_tab_title(raw_title: &str, browser_name: &str) -> String {
        let mut title = raw_title.trim().to_string();

        // 1. Strip Edge multi-page indicators like " и еще 2 страницы", " and 2 more pages", etc.
        if let Some(pos) = title.find(" и еще ") {
            title = title[..pos].trim().to_string();
        } else if let Some(pos) = title.find(" and ") {
            if title[pos..].contains("more page") || title[pos..].contains("more pages") {
                title = title[..pos].trim().to_string();
            }
        }

        // 2. Strip profile and browser suffixes
        let known_suffixes = [
            " — Личный: Microsoft Edge",
            " — Рабочий: Microsoft Edge",
            " - Personal: Microsoft Edge",
            " - Work: Microsoft Edge",
            " — Личный",
            " — Рабочий",
            " - Google Chrome",
            " - Microsoft Edge",
            " — Microsoft Edge",
            " — Mozilla Firefox",
            " - Brave",
            " - Opera",
            " - Opera GX",
            " - Vivaldi",
            " - Zen Browser",
            " - Tor Browser",
            " — Яндекс Браузер",
            " - Яндекс Браузер",
            " — Yandex",
            " - Yandex",
        ];

        for suffix in known_suffixes {
            if let Some(pos) = title.find(suffix) {
                title = title[..pos].trim().to_string();
                break;
            }
        }

        // 3. Fallback trailing strip of " — <Profile>: <Browser>" or " - <Browser>"
        if let Some(pos) = title.rfind(" — ") {
            let after = &title[pos + " — ".len()..];
            if after.contains(':') || after.to_lowercase().contains(&browser_name.to_lowercase()) {
                title = title[..pos].trim().to_string();
            }
        } else if let Some(pos) = title.rfind(" - ") {
            let after = &title[pos + " - ".len()..];
            if after.contains(':') || after.to_lowercase().contains(&browser_name.to_lowercase()) {
                title = title[..pos].trim().to_string();
            }
        }

        title
    }

    pub fn scan_open_browser_tabs() -> Vec<BrowserTabInfo> {
        let mut candidates: Vec<WindowCandidate> = Vec::new();
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_callback),
                LPARAM(&mut candidates as *mut _ as isize),
            );
        }

        if candidates.is_empty() {
            return Vec::new();
        }

        let mut results = Vec::new();
        let mut seen_keys = HashSet::new();

        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: Result<IUIAutomation, _> =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);

            if let Ok(uia) = automation {
                // Condition for Edit control (Address bar)
                let edit_variant = windows::core::VARIANT::from(UIA_EditControlTypeId.0);
                let edit_cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &edit_variant);

                for cand in candidates {
                    let root_res = uia.ElementFromHandle(cand.hwnd);
                    let root = match root_res {
                        Ok(r) => r,
                        Err(_) => continue,
                    };

                    let mut active_url: Option<String> = None;
                    let mut active_domain: Option<String> = None;

                    // Inspect Edit controls (Address bar of active tab)
                    if let Ok(ref cond) = edit_cond {
                        if let Ok(edits) = root.FindAll(TreeScope_Descendants, cond) {
                            let count = edits.Length().unwrap_or(0);
                            for i in 0..count {
                                if let Ok(edit) = edits.GetElement(i) {
                                    if let Ok(pattern) = edit.GetCurrentPattern(UIA_ValuePatternId) {
                                        if let Ok(value_pat) = pattern.cast::<IUIAutomationValuePattern>() {
                                            if let Ok(bstr) = value_pat.CurrentValue() {
                                                let val = bstr.to_string();
                                                let trimmed = val.trim();
                                                if trimmed.starts_with("http://")
                                                    || trimmed.starts_with("https://")
                                                    || (trimmed.contains('.') && !trimmed.contains(' ') && trimmed.len() > 3)
                                                {
                                                    let full_url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                                                        trimmed.to_string()
                                                    } else {
                                                        format!("https://{}", trimmed)
                                                    };
                                                    active_domain = normalize_domain(&full_url);
                                                    active_url = Some(full_url);
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let icon: Option<String> = None;

                    // Collect all open TabItem elements via RawViewWalker
                    let mut tab_elements: Vec<IUIAutomationElement> = Vec::new();
                    if let Ok(walker) = uia.RawViewWalker() {
                        collect_tab_items(&walker, &root, 0, &mut tab_elements);
                    }

                    let mut added_tabs_for_window = 0;

                    for tab_el in tab_elements {
                        let raw_name = tab_el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                        let clean_title = clean_tab_name(&raw_name);
                        if clean_title.is_empty()
                            || clean_title.eq_ignore_ascii_case("new tab")
                            || clean_title.eq_ignore_ascii_case("новая вкладка")
                        {
                            continue;
                        }

                        let mut is_active = false;
                        if let Ok(pat) = tab_el.GetCurrentPattern(UIA_SelectionItemPatternId) {
                            if let Ok(sel_pat) = pat.cast::<IUIAutomationSelectionItemPattern>() {
                                if let Ok(selected) = sel_pat.CurrentIsSelected() {
                                    is_active = selected.as_bool();
                                }
                            }
                        }

                        // Also verify active tab against window title
                        if !is_active && !cand.title.is_empty() {
                            let window_tab_title = clean_tab_title(&cand.title, &cand.browser_name);
                            if !window_tab_title.is_empty() && (
                                window_tab_title.eq_ignore_ascii_case(&clean_title)
                                || window_tab_title.contains(&clean_title)
                                || clean_title.contains(&window_tab_title)
                            ) {
                                is_active = true;
                            }
                        }

                        let (domain_opt, url_str) = if is_active && active_domain.is_some() {
                            (active_domain.clone(), active_url.clone().unwrap_or_default())
                        } else {
                            // Try extracting from hover/help text, then fallback to title inference
                            let help_text = tab_el.CurrentHelpText().map(|b| b.to_string()).unwrap_or_default();
                            let inf_help = if !help_text.is_empty() { infer_domain_from_title(&help_text) } else { None };
                            let inf = inf_help.or_else(|| infer_domain_from_title(&clean_title));
                            let u = inf.as_ref().map(|d| format!("https://{}", d)).unwrap_or_default();
                            (inf, u)
                        };

                        if let Some(domain) = domain_opt {
                            let dedupe_key = format!("{}:{}:{}", cand.pid, clean_title.to_lowercase(), domain);
                            if !seen_keys.contains(&dedupe_key) {
                                seen_keys.insert(dedupe_key);
                                results.push(BrowserTabInfo {
                                    browser_name: cand.browser_name.clone(),
                                    browser_path: cand.exe_path.clone(),
                                    window_title: clean_title,
                                    url: if url_str.is_empty() { format!("https://{}", domain) } else { url_str },
                                    domain,
                                    icon: icon.clone(),
                                    pid: cand.pid,
                                    tab_key: None,
                                });
                                added_tabs_for_window += 1;
                            }
                        }
                    }

                    // Fallback to active tab from address bar if no tab items were found
                    if added_tabs_for_window == 0 {
                        if let (Some(url), Some(domain)) = (active_url, active_domain) {
                            let clean_title = clean_tab_title(&cand.title, &cand.browser_name);
                            let dedupe_key = format!("{}:{}:{}", cand.pid, clean_title.to_lowercase(), domain);
                            if !seen_keys.contains(&dedupe_key) {
                                seen_keys.insert(dedupe_key);
                                results.push(BrowserTabInfo {
                                    browser_name: cand.browser_name.clone(),
                                    browser_path: cand.exe_path.clone(),
                                    window_title: if clean_title.is_empty() { domain.clone() } else { clean_title },
                                    url,
                                    domain,
                                    icon: icon.clone(),
                                    pid: cand.pid,
                                    tab_key: None,
                                });
                            }
                        }
                    }
                }
            }

            CoUninitialize();
        }

        results
    }
}


#[cfg(target_os = "linux")]
mod linux_tab_scanner {
    use super::{normalize_domain, BrowserTabInfo};
    use snss;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};
    use sysinfo::{ProcessesToUpdate, System};

    const RECENT_SESSION_WINDOW: Duration = Duration::from_secs(60 * 60 * 24);

    #[derive(Clone)]
    struct ActiveBrowser {
        name: String,
        pid: u32,
        profile_root: Option<PathBuf>,
    }

    fn browser_kind(raw: &str) -> Option<&'static str> {
        let value = raw.to_ascii_lowercase();
        if value.contains("firefox") || value.contains("librewolf") || value.contains("zen-browser") || value == "zen" || value.contains("floorp") || value.contains("waterfox") { Some("Firefox") }
        else if value.contains("brave") { Some("Brave") }
        else if value.contains("vivaldi") { Some("Vivaldi") }
        else if value.contains("opera") { Some("Opera") }
        else if value.contains("microsoft-edge") || value == "msedge" { Some("Microsoft Edge") }
        else if value.contains("google-chrome") || value == "chrome" { Some("Google Chrome") }
        else if value.contains("chromium") || value == "chrome" { Some("Chromium") }
        else { None }
    }

    fn arg_value(args: &[String], name: &str) -> Option<String> {
        let prefix = format!("{}=", name);
        args.iter().enumerate().find_map(|(index, arg)| {
            arg.strip_prefix(&prefix).map(str::to_string)
                .or_else(|| (arg == name).then(|| args.get(index + 1).cloned()).flatten())
        })
    }

    fn active_browsers() -> Vec<ActiveBrowser> {
        let mut system = System::new();
        system.refresh_processes(ProcessesToUpdate::All);
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for (pid, process) in system.processes() {
            let name = process.name().to_string_lossy();
            let Some(kind) = browser_kind(&name) else { continue };
            let args: Vec<String> = process.cmd().iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
            let profile_root = if kind == "Firefox" {
                arg_value(&args, "-profile").or_else(|| arg_value(&args, "--profile")).map(PathBuf::from)
            } else {
                arg_value(&args, "--user-data-dir").map(PathBuf::from)
            };
            // Browser helper processes share the same user-data directory; keep one PID per profile.
            let key = format!("{}:{}", kind, profile_root.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
            if seen.insert(key) {
                found.push(ActiveBrowser { name: kind.to_string(), pid: pid.as_u32(), profile_root });
            }
        }
        found
    }

    fn is_recent(path: &Path) -> bool {
        let Ok(modified) = path.metadata().and_then(|m| m.modified()) else { return false };
        SystemTime::now().duration_since(modified).map(|age| age <= RECENT_SESSION_WINDOW).unwrap_or(true)
    }

    fn chromium_default_roots(name: &str) -> Vec<PathBuf> {
        let home = dirs::home_dir().unwrap_or_default();
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
        let mut roots = match name {
            "Google Chrome" => vec![config.join("google-chrome")],
            "Brave" => vec![config.join("BraveSoftware/Brave-Browser")],
            "Microsoft Edge" => vec![config.join("microsoft-edge")],
            "Vivaldi" => vec![config.join("vivaldi")],
            "Opera" => vec![config.join("opera")],
            _ => vec![config.join("chromium"), config.join("chromium-browser")],
        };
        let flatpak_ids: &[&str] = match name {
            "Google Chrome" => &["com.google.Chrome"],
            "Brave" => &["com.brave.Browser"],
            "Microsoft Edge" => &["com.microsoft.Edge"],
            "Vivaldi" => &["com.vivaldi.Vivaldi"],
            "Opera" => &["com.opera.Opera"],
            _ => &["org.chromium.Chromium"],
        };
        for id in flatpak_ids { roots.push(home.join(".var/app").join(id).join("config").join("chromium")); }
        match name {
            "Google Chrome" => roots.push(home.join("snap/chromium/common/chromium")),
            "Brave" => roots.push(home.join("snap/brave/common/.config/BraveSoftware/Brave-Browser")),
            "Microsoft Edge" => roots.push(home.join("snap/edge/common/.config/microsoft-edge")),
            "Firefox" => (),
            _ => roots.push(home.join("snap/chromium/common/chromium")),
        }
        roots
    }

    fn chromium_profile_paths(root: &Path) -> Vec<PathBuf> {
        let mut profiles = vec![root.to_path_buf()];
        let Ok(entries) = std::fs::read_dir(root) else { return profiles };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && (path.join("Sessions").is_dir() || path.join("Session").is_file()) {
                profiles.push(path);
            }
        }
        profiles
    }

    fn chromium_session_file(profile: &Path) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        let sessions_dir = profile.join("Sessions");
        if let Ok(entries) = std::fs::read_dir(sessions_dir) {
            candidates.extend(entries.flatten().map(|e| e.path()).filter(|p| {
                p.file_name().and_then(|f| f.to_str()).map(|n| n.starts_with("Session_")).unwrap_or(false) && is_recent(p)
            }));
        }
        if let Ok(entries) = std::fs::read_dir(profile) {
            candidates.extend(entries.flatten().map(|e| e.path()).filter(|p| {
                p.file_name().and_then(|f| f.to_str()).map(|n| n.starts_with("Session_")).unwrap_or(false) && is_recent(p)
            }));
        }
        candidates.into_iter().max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
    }

    fn scan_chromium(browser: &ActiveBrowser, roots: &mut Vec<BrowserTabInfo>) {
        let mut user_roots = browser.profile_root.clone().into_iter().collect::<Vec<_>>();
        if user_roots.is_empty() { user_roots = chromium_default_roots(&browser.name); }
        let mut seen_profiles = HashSet::new();
        for root in user_roots {
            for profile in chromium_profile_paths(&root) {
                if !seen_profiles.insert(profile.clone()) { continue }
                let Some(session) = chromium_session_file(&profile) else { continue };
                let Ok(bytes) = std::fs::read(&session) else { continue };
                let Ok(stream) = snss::read_records(&bytes[..]) else { continue };
                let replay = snss::replay(&stream, snss::Dialect::Session);
                for window in replay.windows {
                  for tab in window.tabs {
                    let nav = tab.current_nav();
                    let url = nav.url.as_str();
                    if !(url.starts_with("https://") || url.starts_with("http://")) { continue }
                    let Some(domain) = normalize_domain(url) else { continue };
                    let title = if nav.title.trim().is_empty() { domain.clone() } else { nav.title.clone() };
                    roots.push(BrowserTabInfo {
                        browser_name: browser.name.clone(), browser_path: None, window_title: title,
                        url: url.to_string(), domain, icon: None, pid: browser.pid,
                        tab_key: Some(format!("{}:{}:{}", profile.display(), window.id, tab.id)),
                    });
                  }
                }
            }
        }
    }

    fn firefox_roots() -> Vec<PathBuf> {
        let home = dirs::home_dir().unwrap_or_default();
        vec![
            home.join(".mozilla/firefox"),
            home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
            home.join("snap/firefox/common/.mozilla/firefox"),
            home.join(".var/app/io.gitlab.librewolf-community/.librewolf"),
        ]
    }

    fn firefox_profiles(root: &Path) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Ok(contents) = std::fs::read_to_string(root.join("profiles.ini")) {
            let mut relative = false;
            let mut path = None;
            for line in contents.lines().chain(std::iter::once("")) {
                if line.starts_with("[") || line.is_empty() {
                    if let Some(value) = path.take() {
                        let candidate = PathBuf::from(value);
                        paths.push(if relative { root.join(candidate) } else { candidate });
                    }
                    relative = false;
                    continue;
                }
                if let Some(value) = line.strip_prefix("IsRelative=") { relative = value == "1"; }
                if let Some(value) = line.strip_prefix("Path=") { path = Some(value.to_string()); }
            }
        }
        if let Ok(entries) = std::fs::read_dir(root) {
            paths.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        paths.sort();
        paths.dedup();
        paths
    }

    fn firefox_tab_values(value: &serde_json::Value) -> Vec<(usize, usize, String, String)> {
        let mut tabs = Vec::new();
        let Some(windows) = value.get("windows").and_then(|v| v.as_array()) else { return tabs };
        for (window_index, window) in windows.iter().enumerate() {
            let Some(window_tabs) = window.get("tabs").and_then(|v| v.as_array()) else { continue };
            for (tab_index, tab) in window_tabs.iter().enumerate() {
                let Some(entries) = tab.get("entries").and_then(|v| v.as_array()) else { continue };
                let index = tab.get("index").and_then(|v| v.as_u64()).unwrap_or(entries.len() as u64).saturating_sub(1) as usize;
                let Some(entry) = entries.get(index) else { continue };
                let Some(url) = entry.get("url").and_then(|v| v.as_str()) else { continue };
                let title = entry.get("title").and_then(|v| v.as_str()).filter(|t| !t.trim().is_empty()).unwrap_or(url);
                tabs.push((window_index, tab_index, url.to_string(), title.to_string()));
            }
        }
        tabs
    }

    fn scan_firefox(browser: &ActiveBrowser, tabs: &mut Vec<BrowserTabInfo>) {
        let mut profiles = browser.profile_root.clone().into_iter().collect::<Vec<_>>();
        if profiles.is_empty() { for root in firefox_roots() { profiles.extend(firefox_profiles(&root)); } }
        let mut seen = HashSet::new();
        for profile in profiles {
            if !seen.insert(profile.clone()) { continue }
            let session = profile.join("sessionstore-backups/recovery.jsonlz4");
            if !is_recent(&session) { continue }
            let Ok(bytes) = std::fs::read(session) else { continue };
            if bytes.len() < 12 || &bytes[..8] != b"mozLz40\0" { continue }
            let size = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
            if size == 0 || size > 64 * 1024 * 1024 { continue }
            let mut decoded = vec![0u8; size];
            if lz4_flex::block::decompress_into(&bytes[12..], &mut decoded).is_err() { continue }
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(&decoded) else { continue };
            for (window_index, tab_index, url, title) in firefox_tab_values(&value) {
                if !(url.starts_with("https://") || url.starts_with("http://")) { continue }
                let Some(domain) = normalize_domain(&url) else { continue };
                tabs.push(BrowserTabInfo {
                    browser_name: browser.name.clone(), browser_path: None,
                    window_title: title, url, domain, icon: None, pid: browser.pid,
                    tab_key: Some(format!("{}:{}:{}", profile.display(), window_index, tab_index)),
                });
            }
        }
    }

    pub fn scan_open_browser_tabs() -> Result<Vec<BrowserTabInfo>, String> {
        let browsers = active_browsers();
        let mut tabs = Vec::new();
        for browser in browsers {
            if browser.name == "Firefox" { scan_firefox(&browser, &mut tabs); }
            else { scan_chromium(&browser, &mut tabs); }
        }
        // The profile stores a window's active tabs; preserve same-domain tabs with different titles.
        let mut seen = HashSet::new();
        tabs.retain(|tab| tab.tab_key.as_ref().map(|key| seen.insert(key.clone())).unwrap_or_else(|| seen.insert(format!("{}:{}:{}:{}", tab.browser_name, tab.pid, tab.url, tab.window_title))));
        tabs.sort_by(|a, b| a.browser_name.cmp(&b.browser_name).then_with(|| a.window_title.cmp(&b.window_title)));
        Ok(tabs)
    }
}

pub fn scan() -> Result<Vec<BrowserTabInfo>, String> {
    #[cfg(target_os = "windows")]
    { Ok(win_tab_scanner::scan_open_browser_tabs()) }
    #[cfg(target_os = "linux")]
    { linux_tab_scanner::scan_open_browser_tabs() }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    { Ok(Vec::new()) }
}
