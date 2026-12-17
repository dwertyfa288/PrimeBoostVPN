use crate::browser_tabs::normalize_domain;

pub async fn resolve(primary: &str) -> Vec<String> {
    let mut domains = std::collections::BTreeSet::new();
    if let Some((_, associated)) = get_ecosystem_domains(primary) {
        domains.extend(associated.iter().filter_map(|domain| normalize_domain(domain)));
    } else {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build();
        if let Ok(client) = client
            && let Ok(response) = client.get(format!("https://{primary}")).send().await
        {
            for name in ["content-security-policy", "content-security-policy-report-only"] {
                for header in response.headers().get_all(name) {
                    if let Ok(policy) = header.to_str() {
                        for directive in policy.split(';') {
                            let mut parts = directive.split_ascii_whitespace();
                            if !matches!(parts.next(), Some("connect-src" | "media-src" | "img-src")) {
                                continue;
                            }
                            for source in parts {
                                if let Some(host) = normalize_domain(source)
                                    && valid_domain(&host)
                                    && !is_telemetry_or_ad_domain(&host)
                                    && !matches!(host.as_str(), "amazonaws.com" | "azure.com" | "cloudflare.com")
                                {
                                    domains.insert(host);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    domains.remove(primary);
    domains.into_iter().collect()
}

pub fn valid_domain(host: &str) -> bool {
    host.len() <= 253 && host.contains('.') && host.parse::<std::net::IpAddr>().is_err()
        && host.rsplit('.').next().is_some_and(|suffix| suffix.bytes().any(|byte| byte.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            !label.is_empty() && label.len() <= 63
                && !label.starts_with('-') && !label.ends_with('-')
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn get_ecosystem_domains(domain: &str) -> Option<(&'static str, &'static [&'static str])> {
    match domain {
        "youtube.com" | "youtu.be" | "m.youtube.com" | "music.youtube.com" => Some((
            "YouTube",
            &[
                "googlevideo.com",
                "ytimg.com",
                "ggpht.com",
                "youtube-nocookie.com",
                "youtu.be",
                "yt.be",
            ],
        )),
        "google.com" => Some((
            "Google",
            &["gstatic.com", "googleapis.com", "googleusercontent.com", "ggpht.com"],
        )),
        "discord.com" | "discord.gg" => Some((
            "Discord",
            &[
                "discord.gg",
                "discordapp.com",
                "discordapp.net",
                "discord.media",
                "discordcdn.com",
            ],
        )),
        "twitch.tv" => Some((
            "Twitch",
            &["ttvnw.net", "jtvnw.net", "twitchcdn.net", "twitchsvc.net"],
        )),
        "steampowered.com" | "steamcommunity.com" => Some((
            "Steam",
            &[
                "steamstatic.com",
                "steamcontent.com",
                "steamcommunity.com",
                "steampowered.com",
                "steamserver.net",
            ],
        )),
        "twitter.com" | "x.com" => Some((
            "X (Twitter)",
            &["x.com", "twitter.com", "twimg.com", "t.co", "x.ai"],
        )),
        "instagram.com" => Some((
            "Instagram",
            &["cdninstagram.com", "fbcdn.net", "facebook.com"],
        )),
        "facebook.com" | "fb.com" => Some((
            "Facebook",
            &["fbcdn.net", "fbsbx.com", "facebook.net"],
        )),
        "spotify.com" => Some((
            "Spotify",
            &["scdn.co", "spotifycdn.com", "spoti.fi", "audio-fa.spotify.com"],
        )),
        "telegram.org" | "t.me" => Some((
            "Telegram",
            &["t.me", "telegram.org", "telegram.me", "telegra.ph"],
        )),
        "reddit.com" => Some((
            "Reddit",
            &["redditmedia.com", "redditstatic.com", "redd.it"],
        )),
        "tiktok.com" => Some((
            "TikTok",
            &[
                "byteoversea.com",
                "ibytedtos.com",
                "tiktokcdn.com",
                "tiktokv.com",
            ],
        )),
        "netflix.com" => Some((
            "Netflix",
            &["nflxvideo.net", "nflximg.net", "nflxext.com", "nflxso.net"],
        )),
        "vk.com" => Some((
            "VKontakte",
            &["userapi.com", "vk-cdn.net", "vkuservideo.net"],
        )),
        "rutube.ru" => Some((
            "RuTube",
            &["rutubelist.ru", "picr.rutube.ru", "cdn-rutube.ru"],
        )),
        "kinopoisk.ru" => Some((
            "Кинопоиск",
            &["yastatic.net", "avatars.mds.yandex.net", "ott-media-strm.yandex.net"],
        )),
        _ => None,
    }
}

/// Blacklist of common analytics, telemetry, and tracking endpoints to ignore when parsing CSP.
fn is_telemetry_or_ad_domain(domain: &str) -> bool {
    let lower = domain.to_lowercase();
    let stems = [
        "google-analytics.com",
        "googletagmanager.com",
        "doubleclick.net",
        "yandex.ru",
        "mc.yandex.ru",
        "sentry.io",
        "clarity.ms",
        "facebook.net",
        "hotjar.com",
        "bugsnag.com",
        "amplitude.com",
        "mixpanel.com",
        "scorecardresearch.com",
        "app-measurement.com",
        "newrelic.com",
        "nr-data.net",
        "adservice.google.com",
        "googlesyndication.com",
    ];

    stems.iter().any(|&stem| lower == stem || lower.ends_with(&format!(".{}", stem)))
}
