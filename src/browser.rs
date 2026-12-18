use std::process::Command;

pub fn open(url: &str) -> Result<(), String> {
    if !is_allowed_url(url) {
        return Err("Адрес не разрешён".into());
    }
    launch(url).map_err(|error| format!("Не удалось открыть браузер: {error}"))
}

fn is_allowed_url(url: &str) -> bool {
    [crate::endpoints::primary_site_url(), crate::endpoints::BACKUP_SITE_URL, "https://t.me"]
        .iter()
        .any(|origin| url.strip_prefix(origin).is_some_and(|path| path.starts_with('/')))
}

#[cfg(test)]
mod tests {
    use super::is_allowed_url;

    #[test]
    fn allows_google_login_without_switching_api_domains() {
        assert!(is_allowed_url(&crate::endpoints::google_auth_url("desktop_test")));
        assert!(is_allowed_url("https://vpn.sphereprime.ru/"));
        assert!(is_allowed_url("https://t.me/example"));
        assert!(!is_allowed_url("https://roxyvpn.ru.example.com/auth/google"));
        assert!(!is_allowed_url("https://roxyvpn.ru@example.com/auth/google"));
    }
}

pub fn open_payment(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
        return Err("Некорректная ссылка оплаты".into());
    }
    launch(url).map_err(|error| format!("Не удалось открыть браузер: {error}"))
}

#[cfg(windows)]
fn launch(url: &str) -> std::io::Result<()> {
    Command::new(crate::paths::system32("rundll32.exe"))
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn launch(url: &str) -> std::io::Result<()> {
    Command::new("xdg-open").arg(url).spawn().map(|_| ())
}
