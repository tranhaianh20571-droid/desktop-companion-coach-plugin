// Separately configured OpenAI-compatible model for the review window.
// The renderer never sees the API key: it is DPAPI-encrypted at rest and only read here.

use std::{
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE},
    redirect::Policy,
    Client, Url,
};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};

const RESPONSE_LIMIT: u64 = 2 * 1024 * 1024;
#[cfg(windows)]
const KEY_ENTROPY: &[u8] = b"desktop-companion/model-key/v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    ForbiddenWindow,
    NotConfigured,
    InvalidEndpoint,
    InvalidModel,
    InvalidKey,
    InvalidOptions,
    KeyUnavailable,
    StorageError,
    Timeout,
    Network,
    Redirect,
    Unauthorized,
    RateLimited,
    Http(u16),
    BadResponse,
    Truncated,
}

impl LlmError {
    pub fn code(&self) -> String {
        match self {
            Self::ForbiddenWindow => "forbidden_window".into(),
            Self::NotConfigured => "model_not_configured".into(),
            Self::InvalidEndpoint => "invalid_endpoint".into(),
            Self::InvalidModel => "invalid_model".into(),
            Self::InvalidKey => "invalid_key".into(),
            Self::InvalidOptions => "invalid_options".into(),
            Self::KeyUnavailable => "key_unavailable".into(),
            Self::StorageError => "storage_error".into(),
            Self::Timeout => "timeout".into(),
            Self::Network => "network".into(),
            Self::Redirect => "redirect".into(),
            Self::Unauthorized => "unauthorized".into(),
            Self::RateLimited => "rate_limited".into(),
            Self::Http(status) => format!("http_{status}"),
            Self::BadResponse => "bad_response".into(),
            Self::Truncated => "truncated".into(),
        }
    }
}

impl Serialize for LlmError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.code())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct StoredModelConfig {
    endpoint: String,
    model: String,
    temperature: f32,
    timeout_secs: u32,
    use_system_proxy: bool,
    preview_before_send: bool,
    /// Base64 of the DPAPI blob. Never the plain key.
    api_key: Option<String>,
}

impl Default for StoredModelConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            model: String::new(),
            temperature: 0.3,
            timeout_secs: 60,
            use_system_proxy: false,
            preview_before_send: true,
            api_key: None,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSettingsView {
    pub endpoint: String,
    pub model: String,
    pub temperature: f32,
    pub timeout_secs: u32,
    pub use_system_proxy: bool,
    pub preview_before_send: bool,
    pub has_key: bool,
    pub configured: bool,
    pub endpoint_host: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSettingsInput {
    pub endpoint: String,
    pub model: String,
    pub temperature: f32,
    pub timeout_secs: u32,
    pub use_system_proxy: bool,
    pub preview_before_send: bool,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_key: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionReport {
    pub latency_ms: u64,
    pub reply: String,
    pub model: String,
}

/// Everything needed for one call. The key lives only for the call's duration.
#[derive(Clone)]
pub struct RuntimeModel {
    pub url: Url,
    pub model: String,
    pub temperature: f32,
    pub timeout_secs: u32,
    pub use_system_proxy: bool,
    pub preview_before_send: bool,
    pub key: Option<String>,
}

impl RuntimeModel {
    pub fn host(&self) -> String {
        endpoint_host(&self.url)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

fn model_file(data_dir: &Path) -> PathBuf {
    data_dir.join("model.json")
}

fn endpoint_host(url: &Url) -> String {
    match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_owned(),
    }
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Accepts a base URL such as `https://api.example.com/v1` or the full
/// `/chat/completions` URL. Plain HTTP is allowed only for this computer.
pub fn chat_url(endpoint: &str) -> Result<Url, LlmError> {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || trimmed.chars().any(char::is_control) {
        return Err(LlmError::InvalidEndpoint);
    }
    let mut url = Url::parse(trimmed).map_err(|_| LlmError::InvalidEndpoint)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host_str().is_none_or(str::is_empty)
    {
        return Err(LlmError::InvalidEndpoint);
    }
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(&url) => {}
        _ => return Err(LlmError::InvalidEndpoint),
    }
    let path = url.path().trim_end_matches('/').to_owned();
    let path = if path.ends_with("/chat/completions") {
        path
    } else {
        format!("{path}/chat/completions")
    };
    url.set_path(&path);
    Ok(url)
}

fn validate_model(model: &str) -> Result<String, LlmError> {
    let model = model.trim();
    if model.is_empty() || model.chars().count() > 128 || model.chars().any(char::is_control) {
        return Err(LlmError::InvalidModel);
    }
    Ok(model.to_owned())
}

fn validate_key(key: &str) -> Result<String, LlmError> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > 512
        || key.chars().any(|c| c.is_control() || c.is_whitespace())
        || HeaderValue::from_str(&format!("Bearer {key}")).is_err()
    {
        return Err(LlmError::InvalidKey);
    }
    Ok(key.to_owned())
}

fn validate_options(input: &ModelSettingsInput) -> Result<(), LlmError> {
    if !input.temperature.is_finite()
        || !(0.0..=2.0).contains(&input.temperature)
        || !(5..=300).contains(&input.timeout_secs)
    {
        return Err(LlmError::InvalidOptions);
    }
    Ok(())
}

#[cfg(windows)]
fn protect(plain: &[u8]) -> Result<Vec<u8>, LlmError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plain.len()).map_err(|_| LlmError::InvalidKey)?,
        pbData: plain.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: KEY_ENTROPY.len() as u32,
        pbData: KEY_ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            windows::core::w!("desktop-companion model key"),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|_| LlmError::KeyUnavailable)?;
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
    }
    Ok(bytes)
}

#[cfg(windows)]
fn unprotect(blob: &[u8]) -> Result<Vec<u8>, LlmError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(blob.len()).map_err(|_| LlmError::KeyUnavailable)?,
        pbData: blob.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: KEY_ENTROPY.len() as u32,
        pbData: KEY_ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|_| LlmError::KeyUnavailable)?;
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
    }
    Ok(bytes)
}

#[cfg(not(windows))]
fn protect(_plain: &[u8]) -> Result<Vec<u8>, LlmError> {
    Err(LlmError::KeyUnavailable)
}

#[cfg(not(windows))]
fn unprotect(_blob: &[u8]) -> Result<Vec<u8>, LlmError> {
    Err(LlmError::KeyUnavailable)
}

fn encrypt_key(key: &str) -> Result<String, LlmError> {
    Ok(STANDARD.encode(protect(key.as_bytes())?))
}

fn decrypt_key(stored: &str) -> Result<String, LlmError> {
    let blob = STANDARD
        .decode(stored)
        .map_err(|_| LlmError::KeyUnavailable)?;
    String::from_utf8(unprotect(&blob)?).map_err(|_| LlmError::KeyUnavailable)
}

fn load_config(path: &Path) -> StoredModelConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_config(path: &Path, config: &StoredModelConfig) -> Result<(), LlmError> {
    let dir = path.parent().ok_or(LlmError::StorageError)?;
    fs::create_dir_all(dir).map_err(|_| LlmError::StorageError)?;
    let text = serde_json::to_string_pretty(config).map_err(|_| LlmError::StorageError)?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|_| LlmError::StorageError)?;
    fs::rename(&temp, path).map_err(|_| LlmError::StorageError)
}

fn view(config: &StoredModelConfig) -> ModelSettingsView {
    let host = chat_url(&config.endpoint)
        .map(|url| endpoint_host(&url))
        .unwrap_or_default();
    ModelSettingsView {
        endpoint: config.endpoint.clone(),
        model: config.model.clone(),
        temperature: config.temperature,
        timeout_secs: config.timeout_secs,
        use_system_proxy: config.use_system_proxy,
        preview_before_send: config.preview_before_send,
        has_key: config.api_key.is_some(),
        configured: !host.is_empty() && !config.model.trim().is_empty(),
        endpoint_host: host,
    }
}

/// Build the next stored config. `api_key: Some("")` is treated as "keep".
fn apply_input(
    previous: &StoredModelConfig,
    input: &ModelSettingsInput,
) -> Result<StoredModelConfig, LlmError> {
    chat_url(&input.endpoint)?;
    let model = validate_model(&input.model)?;
    validate_options(input)?;
    let api_key = match input.api_key.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => Some(encrypt_key(&validate_key(key)?)?),
        _ if input.clear_key => None,
        _ => previous.api_key.clone(),
    };
    Ok(StoredModelConfig {
        endpoint: input.endpoint.trim().to_owned(),
        model,
        temperature: input.temperature,
        timeout_secs: input.timeout_secs,
        use_system_proxy: input.use_system_proxy,
        preview_before_send: input.preview_before_send,
        api_key,
    })
}

fn runtime_from(config: &StoredModelConfig) -> Result<RuntimeModel, LlmError> {
    if config.endpoint.trim().is_empty() || config.model.trim().is_empty() {
        return Err(LlmError::NotConfigured);
    }
    Ok(RuntimeModel {
        url: chat_url(&config.endpoint)?,
        model: validate_model(&config.model)?,
        temperature: config.temperature,
        timeout_secs: config.timeout_secs.clamp(5, 300),
        use_system_proxy: config.use_system_proxy,
        preview_before_send: config.preview_before_send,
        key: config.api_key.as_deref().map(decrypt_key).transpose()?,
    })
}

pub fn load_runtime(data_dir: &Path) -> Result<RuntimeModel, LlmError> {
    runtime_from(&load_config(&model_file(data_dir)))
}

fn client(model: &RuntimeModel) -> Result<Client, LlmError> {
    let timeout = Duration::from_secs(u64::from(model.timeout_secs));
    let mut builder = Client::builder()
        .redirect(Policy::none())
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(15)));
    if !model.use_system_proxy || is_loopback(&model.url) {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|_| LlmError::Network)
}

fn map_transport(err: reqwest::Error) -> LlmError {
    if err.is_timeout() {
        LlmError::Timeout
    } else if err.is_redirect() {
        LlmError::Redirect
    } else {
        LlmError::Network
    }
}

async fn post(client: &Client, model: &RuntimeModel, body: &Value) -> Result<Value, LlmError> {
    let bytes = serde_json::to_vec(body).map_err(|_| LlmError::InvalidOptions)?;
    let mut request = client
        .post(model.url.clone())
        .header(CONTENT_TYPE, "application/json")
        .body(bytes);
    if let Some(key) = &model.key {
        let mut value =
            HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| LlmError::InvalidKey)?;
        value.set_sensitive(true);
        request = request.header(AUTHORIZATION, value);
    }
    let response = request.send().await.map_err(map_transport)?;
    let status = response.status();
    if status.is_redirection() {
        return Err(LlmError::Redirect);
    }
    let body = response.bytes().await.map_err(|_| LlmError::Network)?;
    if body.len() as u64 > RESPONSE_LIMIT {
        return Err(LlmError::BadResponse);
    }
    match status.as_u16() {
        200..=299 => serde_json::from_slice(&body).map_err(|_| LlmError::BadResponse),
        401 | 403 => Err(LlmError::Unauthorized),
        429 => Err(LlmError::RateLimited),
        code => Err(LlmError::Http(code)),
    }
}

fn message_text(value: &Value) -> Option<String> {
    let content = value.pointer("/choices/0/message/content")?;
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// One non-streaming chat call. JSON mode falls back once when a gateway rejects it.
pub async fn chat(
    model: &RuntimeModel,
    messages: &[ChatMessage],
    json_mode: bool,
    max_tokens: Option<u32>,
) -> Result<String, LlmError> {
    let client = client(model)?;
    let mut body = json!({
        "model": model.model,
        "messages": messages,
        "temperature": model.temperature,
        "stream": false,
    });
    if let Some(limit) = max_tokens {
        body["max_tokens"] = json!(limit);
    }
    if json_mode {
        body["response_format"] = json!({ "type": "json_object" });
    }
    let value = match post(&client, model, &body).await {
        Err(LlmError::Http(400 | 422)) if json_mode => {
            if let Some(object) = body.as_object_mut() {
                object.remove("response_format");
            }
            post(&client, model, &body).await?
        }
        other => other?,
    };
    message_text(&value).ok_or_else(|| {
        // Reasoning models can spend the whole output budget before writing an answer.
        if value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("length")
        {
            LlmError::Truncated
        } else {
            LlmError::BadResponse
        }
    })
}

pub fn get_settings(data_dir: &Path) -> Result<ModelSettingsView, LlmError> {
    Ok(view(&load_config(&model_file(data_dir))))
}

pub fn save_settings(
    data_dir: &Path,
    settings: &ModelSettingsInput,
) -> Result<ModelSettingsView, LlmError> {
    let path = model_file(data_dir);
    let next = apply_input(&load_config(&path), settings)?;
    save_config(&path, &next)?;
    Ok(view(&next))
}

pub async fn test_settings(
    data_dir: &Path,
    settings: &ModelSettingsInput,
) -> Result<ConnectionReport, LlmError> {
    let stored = load_config(&model_file(data_dir));
    let mut candidate = apply_input(&stored, settings)?;
    if settings.clear_key
        && settings
            .api_key
            .as_deref()
            .is_none_or(|k| k.trim().is_empty())
    {
        candidate.api_key = None;
    }
    let model = runtime_from(&candidate)?;
    test_connection(&model).await
}

async fn test_connection(model: &RuntimeModel) -> Result<ConnectionReport, LlmError> {
    let started = Instant::now();
    let reply = chat(
        model,
        &[
            ChatMessage {
                role: "system",
                content: "这是连接测试。只回复 OK。".into(),
            },
            ChatMessage {
                role: "user",
                content: "ping".into(),
            },
        ],
        false,
        Some(1024),
    )
    .await?;
    Ok(ConnectionReport {
        latency_ms: started.elapsed().as_millis() as u64,
        reply: reply.chars().take(40).collect(),
        model: model.model.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::mpsc;
    use std::thread;

    fn input(endpoint: &str) -> ModelSettingsInput {
        ModelSettingsInput {
            endpoint: endpoint.into(),
            model: "test-model".into(),
            temperature: 0.2,
            timeout_secs: 5,
            use_system_proxy: false,
            preview_before_send: true,
            api_key: None,
            clear_key: false,
        }
    }

    #[tokio::test]
    async fn endpoint_rules_accept_https_and_local_http_only() {
        assert_eq!(
            chat_url("https://api.example.com/v1").unwrap().as_str(),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            chat_url("http://127.0.0.1:8788/v1/chat/completions/")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:8788/v1/chat/completions"
        );
        assert!(chat_url("http://localhost:1234").is_ok());
        assert!(chat_url("http://[::1]:9/v1").is_ok());
        for bad in [
            "",
            "http://api.example.com/v1",
            "ftp://127.0.0.1/",
            "https://user:pass@api.example.com/v1",
            "https://api.example.com/v1?key=1",
            "https://api.example.com/v1#x",
            "not a url",
        ] {
            assert_eq!(
                chat_url(bad).unwrap_err(),
                LlmError::InvalidEndpoint,
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn options_and_keys_are_validated() {
        let mut bad = input("https://api.example.com/v1");
        bad.temperature = 3.0;
        assert_eq!(
            validate_options(&bad).unwrap_err(),
            LlmError::InvalidOptions
        );
        bad.temperature = 0.5;
        bad.timeout_secs = 1;
        assert_eq!(
            validate_options(&bad).unwrap_err(),
            LlmError::InvalidOptions
        );
        assert_eq!(validate_key("a b").unwrap_err(), LlmError::InvalidKey);
        assert_eq!(validate_model(" ").unwrap_err(), LlmError::InvalidModel);
        assert_eq!(LlmError::Http(502).code(), "http_502");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn key_is_encrypted_at_rest_and_kept_unless_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.json");
        let mut settings = input("https://api.example.com/v1");
        settings.api_key = Some("sk-secret-value-123".into());
        let saved = apply_input(&StoredModelConfig::default(), &settings).unwrap();
        save_config(&path, &saved).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("sk-secret-value-123"));
        assert!(view(&load_config(&path)).has_key);
        assert_eq!(
            runtime_from(&load_config(&path)).unwrap().key.as_deref(),
            Some("sk-secret-value-123")
        );
        settings.api_key = Some(String::new());
        let kept = apply_input(&load_config(&path), &settings).unwrap();
        assert_eq!(kept.api_key, saved.api_key);
        settings.clear_key = true;
        assert!(apply_input(&kept, &settings).unwrap().api_key.is_none());
        let serialized = serde_json::to_string(&view(&kept)).unwrap();
        assert!(!serialized.contains("apiKey"));
    }

    struct Reply {
        status: &'static str,
        headers: &'static str,
        body: String,
    }

    // Serves the given replies in order and reports each request head + body.
    fn serve(replies: Vec<Reply>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let _ = tx.send(format!("{head}\n{}", String::from_utf8_lossy(&body)));
                let response = format!(
                    "HTTP/1.1 {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.status,
                    reply.headers,
                    reply.body.len(),
                    reply.body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}/v1"), rx)
    }

    fn runtime(endpoint: &str, key: Option<&str>) -> RuntimeModel {
        RuntimeModel {
            url: chat_url(endpoint).unwrap(),
            model: "test-model".into(),
            temperature: 0.2,
            timeout_secs: 5,
            use_system_proxy: false,
            preview_before_send: true,
            key: key.map(str::to_owned),
        }
    }

    fn ok_body(text: &str) -> String {
        json!({ "choices": [{ "message": { "role": "assistant", "content": text } }] }).to_string()
    }

    #[tokio::test]
    async fn chat_sends_bearer_key_and_reads_content() {
        let (endpoint, requests) = serve(vec![Reply {
            status: "200 OK",
            headers: "Content-Type: application/json\r\n",
            body: ok_body("OK"),
        }]);
        let model = runtime(&endpoint, Some("sk-test-key"));
        let report = test_connection(&model).await.unwrap();
        assert_eq!(report.reply, "OK");
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request.contains("authorization: Bearer sk-test-key"));
        assert!(request.contains("\"model\":\"test-model\""));
    }

    #[tokio::test]
    async fn json_mode_retries_without_response_format_on_400() {
        let (endpoint, requests) = serve(vec![
            Reply {
                status: "400 Bad Request",
                headers: "",
                body: "{\"error\":\"unsupported response_format\"}".into(),
            },
            Reply {
                status: "200 OK",
                headers: "",
                body: ok_body("{\"text\":\"好\"}"),
            },
        ]);
        let model = runtime(&endpoint, None);
        let messages = [ChatMessage {
            role: "user",
            content: "x".into(),
        }];
        assert_eq!(
            chat(&model, &messages, true, None).await.unwrap(),
            "{\"text\":\"好\"}"
        );
        assert!(requests.recv().unwrap().contains("response_format"));
        assert!(!requests.recv().unwrap().contains("response_format"));
    }

    #[tokio::test]
    async fn failures_map_to_codes_without_echoing_secrets() {
        let (endpoint, _requests) = serve(vec![
            Reply {
                status: "302 Found",
                headers: "Location: http://127.0.0.1:1/\r\n",
                body: String::new(),
            },
            Reply {
                status: "401 Unauthorized",
                headers: "",
                body: "{\"error\":\"bad key sk-test-key\"}".into(),
            },
            Reply {
                status: "200 OK",
                headers: "",
                body: "x".repeat(RESPONSE_LIMIT as usize + 10),
            },
            Reply {
                status: "200 OK",
                headers: "",
                body: "{\"choices\":[]}".into(),
            },
            Reply {
                status: "200 OK",
                headers: "",
                body: json!({ "choices": [{ "message": { "content": "", "reasoning_content": "thinking" }, "finish_reason": "length" }] }).to_string(),
            },
        ]);
        let model = runtime(&endpoint, Some("sk-test-key"));
        let messages = [ChatMessage {
            role: "user",
            content: "x".into(),
        }];
        let mut errors = Vec::new();
        for _ in 0..5 {
            errors.push(chat(&model, &messages, false, None).await.unwrap_err());
        }
        assert_eq!(
            errors,
            [
                LlmError::Redirect,
                LlmError::Unauthorized,
                LlmError::BadResponse,
                LlmError::BadResponse,
                LlmError::Truncated
            ]
        );
        for error in errors {
            assert!(!error.code().contains("sk-test-key"));
        }
    }

    #[tokio::test]
    async fn slow_server_times_out() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let held = listener.accept();
            thread::sleep(Duration::from_secs(8));
            drop(held);
        });
        let model = runtime(&format!("http://127.0.0.1:{port}/v1"), None);
        let messages = [ChatMessage {
            role: "user",
            content: "x".into(),
        }];
        assert_eq!(
            chat(&model, &messages, false, None).await.unwrap_err(),
            LlmError::Timeout
        );
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "calls the endpoint in COACH_LIVE_ENDPOINT with a synthetic ping"]
    async fn live_gateway_ping() {
        let endpoint = std::env::var("COACH_LIVE_ENDPOINT").unwrap();
        let model = RuntimeModel {
            url: chat_url(&endpoint).unwrap(),
            model: std::env::var("COACH_LIVE_MODEL").unwrap(),
            temperature: 0.2,
            timeout_secs: 60,
            use_system_proxy: false,
            preview_before_send: true,
            key: std::env::var("COACH_LIVE_KEY")
                .ok()
                .filter(|k| !k.is_empty()),
        };
        let report = test_connection(&model).await.unwrap();
        println!(
            "LIVE latency_ms={} reply_chars={}",
            report.latency_ms,
            report.reply.chars().count()
        );
    }
}
