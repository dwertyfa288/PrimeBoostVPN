use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    NoSubscription,
    NoKeys,
    KeyRateLimited,
    Server(String),
    Network(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("Сессия истекла, войдите снова"),
            Self::NoSubscription => f.write_str("Нет активной подписки"),
            Self::NoKeys => f.write_str("Нет рабочих серверов"),
            Self::KeyRateLimited => f.write_str("Слишком много запросов ключей. Повторите подключение через минуту."),
            Self::Server(message) => f.write_str(message),
            Self::Network(message) => write!(f, "Нет связи с сервером: {message}"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct AuthResult {
    pub token: String,
    pub user: User,
}

pub enum PollStatus {
    Pending,
    Expired,
    Done(AuthResult),
}

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .no_proxy()
        .user_agent("PrimeVPN-Astra/0.1")
        .build()
        .expect("http client")
}

pub(crate) async fn send(request: reqwest::RequestBuilder) -> Result<(u16, String), ApiError> {
    send_request(request, true).await
}

pub(crate) async fn send_direct(request: reqwest::RequestBuilder) -> Result<(u16, String), ApiError> {
    send_request(request, false).await
}

async fn send_request(request: reqwest::RequestBuilder, failover: bool) -> Result<(u16, String), ApiError> {
    let request = request
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .build()
        .map_err(|error| ApiError::Network(error.without_url().to_string()))?;
    let request_url = request.url().clone();
    let primary_url = if failover && request_url.host_str() == Some("roxyvpn.ru") {
        crate::endpoints::alternate_api_url(&request_url).unwrap_or(request_url)
    } else {
        request_url
    };
    let backup_url = failover.then(|| crate::endpoints::alternate_api_url(&primary_url)).flatten();
    let client = client();
    let mut primary_request = request.try_clone().expect("API request can be cloned");
    *primary_request.url_mut() = primary_url;
    let response = match client.execute(primary_request).await {
        Ok(response) => response,
        Err(error) => {
            let Some(backup_url) = backup_url else {
                return Err(ApiError::Network(error.without_url().to_string()));
            };
            let mut backup_request = request;
            *backup_request.url_mut() = backup_url;
            match client.execute(backup_request).await {
                Ok(response) => response,
                Err(backup_error) => return Err(ApiError::Network(backup_error.without_url().to_string())),
            }
        }
    };
    if failover {
        crate::endpoints::set_active_domain(response.url());
    }
    let status = response.status().as_u16();
    let body = response
        .text()
        .await
        .map_err(|error| ApiError::Network(error.without_url().to_string()))?;
    Ok((status, body))
}

pub(crate) fn server_message(body: &str, fallback: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("error").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| fallback.to_owned())
}

fn parse_auth(body: &str) -> Option<AuthResult> {
    let value: Value = serde_json::from_str(body).ok()?;
    let token = value.get("token")?.as_str()?.to_owned();
    let user: User = serde_json::from_value(value.get("user")?.clone()).ok()?;
    Some(AuthResult { token, user })
}

pub async fn desktop_auth_status(hash: &str) -> Result<PollStatus, ApiError> {
    let (status, body) = send_direct(client().get(crate::endpoints::google_auth_status_url(hash))).await?;
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    match value.get("status").and_then(Value::as_str) {
        Some("success") => parse_auth(&body)
            .map(PollStatus::Done)
            .ok_or_else(|| ApiError::Server("Некорректный ответ сервера".into())),
        _ if status >= 500 => Err(ApiError::Server(server_message(&body, "Ошибка сервера"))),
        _ => Ok(PollStatus::Pending),
    }
}

pub async fn telegram_start() -> Result<(String, String), ApiError> {
    let request = client()
        .post(format!("{}/auth/telegram/start", crate::endpoints::site_api()))
        .json(&json!({}));
    let (status, body) = send(request).await?;
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let code = value.get("code").and_then(Value::as_str);
    let link = value.get("link").and_then(Value::as_str);
    match (status, code, link) {
        (200, Some(code), Some(link)) => Ok((code.to_owned(), link.to_owned())),
        _ => Err(ApiError::Server(server_message(&body, "Не удалось начать вход через Telegram"))),
    }
}

pub async fn telegram_status(code: &str) -> Result<PollStatus, ApiError> {
    let (status, body) = send(client().get(format!("{}/auth/telegram/status/{code}", crate::endpoints::site_api()))).await?;
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    match value.get("status").and_then(Value::as_str) {
        Some("confirmed") => parse_auth(&body)
            .map(PollStatus::Done)
            .ok_or_else(|| ApiError::Server("Некорректный ответ сервера".into())),
        Some("expired") | Some("not_found") => Ok(PollStatus::Expired),
        _ if status >= 500 => Err(ApiError::Server(server_message(&body, "Ошибка сервера"))),
        _ => Ok(PollStatus::Pending),
    }
}

pub async fn me(token: &str) -> Result<User, ApiError> {
    let (status, body) = send(client().get(format!("{}/auth/me", crate::endpoints::site_api())).bearer_auth(token)).await?;
    match status {
        200 => serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| serde_json::from_value(value.get("user")?.clone()).ok())
            .ok_or_else(|| ApiError::Server("Некорректный ответ сервера".into())),
        401 | 403 => Err(ApiError::Unauthorized),
        _ => Err(ApiError::Server(server_message(&body, "Ошибка сервера"))),
    }
}

pub async fn has_subscription(token: &str) -> Result<bool, ApiError> {
    let request = client()
        .get(format!("{}/subscriptions/check-access", crate::endpoints::site_api()))
        .bearer_auth(token);
    let (status, body) = send(request).await?;
    match status {
        200 => Ok(serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| value.get("has_access").and_then(Value::as_bool))
            .unwrap_or(false)),
        401 | 403 => Err(ApiError::Unauthorized),
        _ => Err(ApiError::Server(server_message(&body, "Ошибка проверки подписки"))),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerLocation {
    #[serde(rename = "location")]
    pub id: String,
    pub available: bool,
    #[serde(default)]
    pub score_ms: u64,
}

#[derive(Deserialize)]
struct LocationsResponse {
    locations: Vec<ServerLocation>,
}

#[derive(Deserialize)]
pub struct IssuedKey {
    pub key_id: String,
    pub key: String,
}

pub async fn fetch_locations(token: &str) -> Result<Vec<ServerLocation>, ApiError> {
    let request = client()
        .get(format!("{}/vpn/locations", crate::endpoints::site_api()))
        .bearer_auth(token);
    let (status, body) = send(request).await?;
    match status {
        200 => serde_json::from_str::<LocationsResponse>(&body)
            .map(|response| response.locations.into_iter().filter(|location| location.available).collect())
            .map_err(|_| ApiError::Server("Некорректный ответ сервера".into())),
        401 | 403 => Err(ApiError::Unauthorized),
        _ => Err(ApiError::Server(server_message(&body, "Ошибка получения локаций"))),
    }
}

pub async fn fetch_key(token: &str, location: &str, excluded: &[String]) -> Result<IssuedKey, ApiError> {
    let request = client()
        .post(format!("{}/vpn/connect", crate::endpoints::site_api()))
        .bearer_auth(token)
        .json(&json!({ "location": location, "exclude": excluded }));
    let (status, body) = send(request).await?;
    match status {
        200 => match serde_json::from_str::<IssuedKey>(&body) {
            Ok(issued) if issued.key.starts_with("vless://") => Ok(issued),
            _ => Err(ApiError::Server("Сервер вернул некорректный ключ".into())),
        },
        401 | 403 => Err(ApiError::Unauthorized),
        402 => Err(ApiError::NoSubscription),
        429 => Err(ApiError::KeyRateLimited),
        503 => Err(ApiError::NoKeys),
        _ => Err(ApiError::Server(format!("Сервер ключей ответил {status}"))),
    }
}

pub async fn report_failed_key(token: &str, key_id: &str) {
    let request = client()
        .post(format!("{}/vpn/report", crate::endpoints::site_api()))
        .bearer_auth(token)
        .json(&json!({ "key_id": key_id }));
    let _ = send(request).await;
}
