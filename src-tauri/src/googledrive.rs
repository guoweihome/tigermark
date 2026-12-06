use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CLIENT_ID: &str = match option_env!("GOOGLE_CLIENT_ID") {
    Some(value) => value,
    None => "",
};
const CLIENT_SECRET: &str = match option_env!("GOOGLE_CLIENT_SECRET") {
    Some(value) => value,
    None => "",
};
const REDIRECT_URI: &str = "http://127.0.0.1:47322/callback";
const AUTH_PORT: u16 = 47322;
const SCOPES: &str = "openid email https://www.googleapis.com/auth/drive.file";
const DRIVE: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const FOLDER: &str = "application/vnd.google-apps.folder";
const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

static BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn try_busy() -> Result<BusyGuard, String> {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("Google Drive 正在处理另一个请求".into());
    }
    Ok(BusyGuard)
}

fn missing_client() -> Result<(), String> {
    if CLIENT_ID.is_empty() {
        return Err("还没有配置 Google 客户端。构建时需要设置 GOOGLE_CLIENT_ID 和 GOOGLE_CLIENT_SECRET。".into());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveStatus {
    pub connected: bool,
    pub enabled: bool,
    pub account: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveSyncReport {
    pub account: String,
    pub folder: String,
    pub uploaded: u32,
    pub downloaded: u32,
    pub skipped: u32,
    pub unsaved_skipped: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredToken {
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    account: String,
    #[serde(default)]
    enabled: bool,
}

struct LocalFile {
    rel: String,
    path: PathBuf,
    size: u64,
    modified: i64,
}

struct RemoteFile {
    id: String,
    rel: String,
    size: u64,
    modified: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

#[derive(Deserialize)]
struct DriveFile {
    id: String,
    name: String,
    #[serde(rename = "mimeType")]
    mime_type: Option<String>,
    size: Option<serde_json::Value>,
    #[serde(rename = "modifiedTime")]
    modified: Option<String>,
}

#[derive(Deserialize)]
struct DriveList {
    #[serde(default)]
    files: Vec<DriveFile>,
    #[serde(rename = "nextPageToken")]
    next: Option<String>,
}

enum SyncAction {
    Upload,
    Download,
    Skip,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

fn http_client() -> Result<reqwest::Client, String> {
    crate::net::http_client_for("https://oauth2.googleapis.com/token")
}

fn token_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    Ok(dir.join("googledrive.json"))
}

fn load_token(app: &AppHandle) -> Result<Option<StoredToken>, String> {
    let path = token_path(app)?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map(Some).map_err(|err| err.to_string())
}

fn save_token(app: &AppHandle, token: &StoredToken) -> Result<(), String> {
    let path = token_path(app)?;
    let raw = serde_json::to_string(token).map_err(|err| err.to_string())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| err.to_string())?;
    file.write_all(raw.as_bytes()).map_err(|err| err.to_string())?;
    Ok(())
}

fn clear_token(app: &AppHandle) -> Result<(), String> {
    let path = token_path(app)?;
    if path.exists() {
        fs::remove_file(path).map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn encode_seg(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn form_pair(key: &str, value: &str) -> String {
    format!("{}={}", encode_seg(key), encode_seg(value))
}

fn decode_component(value: &str) -> String {
    let value = value.replace('+', " ");
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(path: &str, key: &str) -> Option<String> {
    let query = path.split_once('?')?.1.split(' ').next().unwrap_or("");
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_component(name) == key {
            return Some(decode_component(value));
        }
    }
    None
}

fn days_from_civil(mut year: i32, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    year -= i32::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = (year - era * 400) as u32;
    let day_of_year = (153 * (month + if month > 2 { 0 } else { 12 } - 3) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some((era as i64) * 146097 + day_of_era as i64 - 719468)
}

fn parse_rfc3339(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.len() < 19 {
        return None;
    }
    let year: i32 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    let hour: u32 = value.get(11..13)?.parse().ok()?;
    let minute: u32 = value.get(14..16)?.parse().ok()?;
    let second: u32 = value.get(17..19)?.parse().ok()?;
    let mut rest = value.get(19..)?;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits = stripped
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(stripped.len());
        rest = stripped.get(digits..)?;
    }
    let days = days_from_civil(year, month, day)?;
    let mut secs = days * 86400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64;
    if rest == "Z" || rest.eq_ignore_ascii_case("z") || rest.is_empty() {
        return Some(secs);
    }
    let sign = *rest.as_bytes().first()?;
    if sign != b'+' && sign != b'-' {
        return None;
    }
    let offset_hour: i64 = rest.get(1..3)?.parse().ok()?;
    let offset_minute: i64 = rest.get(4..6)?.parse().ok()?;
    let offset = offset_hour * 3600 + offset_minute * 60;
    if sign == b'+' {
        secs -= offset;
    } else {
        secs += offset;
    }
    Some(secs)
}

fn file_size(value: &Option<serde_json::Value>) -> u64 {
    match value {
        Some(serde_json::Value::String(text)) => text.parse().unwrap_or(0),
        Some(serde_json::Value::Number(number)) => number.as_u64().unwrap_or(0),
        _ => 0,
    }
}

fn error_text(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value["error_description"]
                .as_str()
                .or_else(|| value["error"]["message"].as_str())
                .or_else(|| value["error"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(240).collect())
}

fn friendly_auth_error(body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if lower.contains("access_denied") {
        return "已取消 Google Drive 登录".into();
    }
    if lower.contains("redirect_uri_mismatch") || lower.contains("redirect uri") {
        return "重定向地址不匹配。请把 Google 客户端的重定向地址设为 http://127.0.0.1:47322/callback。".into();
    }
    if lower.contains("invalid_grant") {
        return "Google Drive 登录已失效，请重新连接".into();
    }
    let description = error_text(body);
    if description.trim().is_empty() {
        "Google Drive 登录失败".into()
    } else {
        format!("Google Drive 登录失败：{description}")
    }
}

fn api_error(status: u16, body: &str) -> String {
    if status == 401 {
        return "Google Drive 登录已失效，请重新连接".into();
    }
    if status == 403 {
        return "Google Drive 拒绝这次访问。请重新连接，并确认账号可以在 drive.google.com 新建文件。".into();
    }
    let description = error_text(body);
    if description.trim().is_empty() {
        format!("Google Drive 请求失败（{status}）")
    } else {
        format!("Google Drive 请求失败：{description}")
    }
}

fn should_skip_name(name: &str) -> bool {
    name.starts_with('.')
        || name == "node_modules"
        || name.eq_ignore_ascii_case("thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

fn decide(local: Option<(i64, u64)>, remote: Option<(i64, u64)>) -> SyncAction {
    match (local, remote) {
        (Some(_), None) => SyncAction::Upload,
        (None, Some(_)) => SyncAction::Download,
        (Some((local_time, local_size)), Some((remote_time, remote_size))) => {
            if local_size == remote_size && (local_time - remote_time).abs() <= 2 {
                SyncAction::Skip
            } else if local_time > remote_time {
                SyncAction::Upload
            } else if remote_time > local_time {
                SyncAction::Download
            } else if local_size != remote_size {
                SyncAction::Upload
            } else {
                SyncAction::Skip
            }
        }
        (None, None) => SyncAction::Skip,
    }
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|err| err.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn drive_quote(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "\\'")
}

fn auth_form(mut pairs: Vec<String>) -> String {
    if !CLIENT_SECRET.is_empty() {
        pairs.push(form_pair("client_secret", CLIENT_SECRET));
    }
    pairs.join("&")
}

async fn exchange_token(form: String) -> Result<TokenResponse, String> {
    let client = http_client()?;
    let response = client
        .post("https://oauth2.googleapis.com/token")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|err| {
            format!(
                "无法连接 Google 登录服务：{}",
                crate::net::describe_error(&err)
            )
        })?;
    if !response.status().is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(friendly_auth_error(&body));
    }
    response
        .json()
        .await
        .map_err(|err| format!("登录响应无法解析：{err}"))
}

async fn account_name(client: &reqwest::Client, access_token: &str) -> Result<String, String> {
    let response = client
        .get("https://www.googleapis.com/oauth2/v2/userinfo")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        return Err(api_error(status, &body));
    }
    let value: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    Ok(value["email"]
        .as_str()
        .filter(|email| !email.is_empty())
        .unwrap_or("Google Drive")
        .to_string())
}

async fn ensure_token(app: &AppHandle) -> Result<StoredToken, String> {
    let mut token = load_token(app)?.ok_or_else(|| "请先连接 Google Drive".to_string())?;
    if token.expires_at > now_secs() + 60 {
        return Ok(token);
    }
    let form = auth_form(vec![
        form_pair("client_id", CLIENT_ID),
        form_pair("grant_type", "refresh_token"),
        form_pair("refresh_token", &token.refresh_token),
    ]);
    let refreshed = match exchange_token(form).await {
        Ok(value) => value,
        Err(err) => {
            if err.contains("失效") || err.to_ascii_lowercase().contains("invalid_grant") {
                let _ = clear_token(app);
            }
            return Err(err);
        }
    };
    token.access_token = refreshed.access_token;
    if let Some(refresh) = refreshed.refresh_token {
        token.refresh_token = refresh;
    }
    token.expires_at = now_secs() + refreshed.expires_in;
    if token.account.is_empty() {
        let client = http_client()?;
        token.account = account_name(&client, &token.access_token)
            .await
            .unwrap_or_default();
    }
    save_token(app, &token)?;
    Ok(token)
}

async fn read_login_request(stream: &mut TcpStream) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if bytes.len() > 16_384 {
            return Err("登录回调无效".into());
        }
        let read = tokio::time::timeout(Duration::from_secs(8), stream.read(&mut chunk))
            .await
            .map_err(|_| "登录回调中断".to_string())?
            .map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    let line = text.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if method != "GET" {
        return Ok(String::new());
    }
    Ok(path.to_string())
}

pub struct OauthReturn {
    slot: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl Default for OauthReturn {
    fn default() -> Self {
        Self {
            slot: std::sync::Mutex::new(None),
        }
    }
}

pub fn signal_oauth_return(app: &AppHandle) {
    let Some(state) = app.try_state::<OauthReturn>() else {
        return;
    };
    let sender = state
        .slot
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take();
    drop(state);
    if let Some(sender) = sender {
        let _ = sender.send(());
    }
}

fn reveal_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    #[cfg(desktop)]
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn login_page(ok: bool) -> String {
    if ok {
        r#"<!doctype html>
<html lang="zh-CN">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>回到 TigerMark</title>
<style>
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: #f4f1ea; color: #1c2430; font-family: "Segoe UI", sans-serif; }
  main { width: min(420px, calc(100vw - 48px)); padding: 28px 28px 24px; background: #fff; border-radius: 16px; box-shadow: 0 16px 40px rgba(28, 36, 48, 0.12); }
  h1 { margin: 0 0 8px; font-size: 22px; }
  p { margin: 0; line-height: 1.6; color: #3a4452; }
  a.open { display: flex; align-items: center; justify-content: center; margin-top: 20px; height: 40px; border-radius: 8px; background: #12181f; color: #f4f6f8; text-decoration: none; }
  button { margin-top: 12px; width: 100%; height: 36px; border: 1px solid #c9c3b8; border-radius: 8px; background: transparent; color: #12181f; font: inherit; cursor: pointer; }
</style>
<main>
  <h1>Google 授权成功</h1>
  <p>点下面的按钮后，浏览器会询问是否打开 TigerMark。确认后焦点回到应用，再继续完成登录。</p>
  <a class="open" href="tigermark://oauth/continue">返回 TigerMark</a>
  <p class="note">请在弹出的确认框里选择打开。</p>
  <button type="button" id="stay">没有弹出确认？点此继续登录</button>
</main>
<script>
  document.getElementById('stay').addEventListener('click', async () => {
    const button = document.getElementById('stay');
    button.disabled = true;
    try { await fetch('/continue'); } catch (e) {}
    document.querySelector('main').innerHTML = '<h1>已回到 TigerMark</h1><p>可以关闭这个页面，登录会在应用里继续。</p>';
  });
</script>
"#
        .to_string()
    } else {
        "<!doctype html><meta charset=\"utf-8\"><title>TigerMark</title><body style=\"font-family:sans-serif;padding:48px\"><p>登录没有完成，请回到 TigerMark 再试一次。</p>".to_string()
    }
}

async fn write_html(stream: &mut TcpStream, status: &str, body: &str) {
    let payload = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(payload.as_bytes()).await;
}

async fn write_empty(stream: &mut TcpStream) {
    let payload = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(payload.as_bytes()).await;
}

async fn wait_for_code(
    listener: TcpListener,
    expected_state: &str,
    app: &AppHandle,
) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let code = loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("登录超时，请重新连接".into());
        }
        let (mut stream, _) = tokio::time::timeout(remaining, listener.accept())
            .await
            .map_err(|_| "登录超时，请重新连接".to_string())?
            .map_err(|err| err.to_string())?;
        let path = read_login_request(&mut stream).await.unwrap_or_default();
        if path.starts_with("/favicon") {
            write_empty(&mut stream).await;
            continue;
        }
        if !path.starts_with("/callback") {
            write_html(&mut stream, "404 Not Found", &login_page(false)).await;
            continue;
        }
        if let Some(error) = query_param(&path, "error") {
            write_html(&mut stream, "400 Bad Request", &login_page(false)).await;
            let description = query_param(&path, "error_description").unwrap_or(error);
            return Err(friendly_auth_error(&description));
        }
        let state = query_param(&path, "state").unwrap_or_default();
        let code = query_param(&path, "code").unwrap_or_default();
        if state != expected_state || code.is_empty() {
            write_html(&mut stream, "400 Bad Request", &login_page(false)).await;
            return Err("登录回调无效，请重新连接".into());
        }
        write_html(&mut stream, "200 OK", &login_page(true)).await;
        break code;
    };

    let receiver = if let Some(state) = app.try_state::<OauthReturn>() {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        *state.slot.lock().unwrap_or_else(|err| err.into_inner()) = Some(sender);
        Some(receiver)
    } else {
        None
    };
    let confirm_deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let http_confirm = async {
        loop {
            let remaining = confirm_deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err("登录超时，请重新连接".to_string());
            }
            let (mut stream, _) = tokio::time::timeout(remaining, listener.accept())
                .await
                .map_err(|_| "登录超时，请重新连接".to_string())?
                .map_err(|err| err.to_string())?;
            let path = read_login_request(&mut stream).await.unwrap_or_default();
            if path.starts_with("/continue") {
                write_empty(&mut stream).await;
                return Ok(());
            }
            if path.starts_with("/favicon") {
                write_empty(&mut stream).await;
                continue;
            }
            write_html(&mut stream, "404 Not Found", &login_page(false)).await;
        }
    };
    let opened = async {
        match receiver {
            Some(receiver) => receiver.await.map_err(|_| "登录确认已取消".to_string()),
            None => std::future::pending().await,
        }
    };
    let confirmed = tokio::select! {
        result = http_confirm => result,
        result = opened => result,
    };
    if let Some(state) = app.try_state::<OauthReturn>() {
        state.slot.lock().unwrap_or_else(|err| err.into_inner()).take();
    }
    confirmed?;
    Ok(code)
}

fn collect_local(dir: &Path, rel: &str, out: &mut Vec<LocalFile>, depth: u8) -> Result<(), String> {
    if depth > 16 {
        return Err("文件夹层级超过 16 层，这次没有继续同步。".into());
    }
    if out.len() > 5000 {
        return Err("文件超过 5000 个，这次没有继续同步。".into());
    }
    let entries = fs::read_dir(dir).map_err(|err| err.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if should_skip_name(&name) {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().map_err(|err| err.to_string())?;
        let child_rel = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{}", entry.file_name().to_string_lossy())
        };
        if kind.is_dir() {
            collect_local(&path, &child_rel, out, depth + 1)?;
        } else if kind.is_file() {
            let meta = entry.metadata().map_err(|err| err.to_string())?;
            if meta.len() > MAX_FILE_BYTES {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|time| time.as_secs() as i64)
                .unwrap_or(0);
            out.push(LocalFile {
                rel: child_rel,
                path,
                size: meta.len(),
                modified,
            });
        }
    }
    Ok(())
}

fn touch(path: &Path, secs: i64) {
    if secs <= 0 {
        return;
    }
    let Ok(file) = File::options().write(true).open(path) else {
        return;
    };
    let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(secs as u64));
}

fn safe_relative(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.contains('\\')
        || rel.split('/').any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("远程路径不安全".into());
    }
    Ok(PathBuf::from(rel))
}

fn same_path(left: &str, right: &str) -> bool {
    left.replace('\\', "/").trim_end_matches('/') == right.replace('\\', "/").trim_end_matches('/')
}

async fn drive_json(
    client: &reqwest::Client,
    token: &str,
    method: reqwest::Method,
    url: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut request = client.request(method, url).bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let text = response.text().await.unwrap_or_default();
        return Err(api_error(status, &text));
    }
    if status == 204 {
        return Ok(serde_json::Value::Null);
    }
    response.json().await.map_err(|err| err.to_string())
}

async fn find_child(
    client: &reqwest::Client,
    token: &str,
    parent_id: &str,
    name: &str,
    folder: bool,
) -> Result<Option<DriveFile>, String> {
    let mut query = format!(
        "name = '{}' and '{}' in parents and trashed = false",
        drive_quote(name),
        drive_quote(parent_id)
    );
    if folder {
        query.push_str(&format!(" and mimeType = '{FOLDER}'"));
    }
    let url = format!(
        "{DRIVE}/files?pageSize=10&fields=files(id,name,mimeType,size,modifiedTime)&q={}",
        encode_seg(&query)
    );
    let value = drive_json(client, token, reqwest::Method::GET, &url, None).await?;
    let list: DriveList = serde_json::from_value(value).map_err(|err| err.to_string())?;
    Ok(list.files.into_iter().find(|file| file.name == name))
}

async fn create_folder(
    client: &reqwest::Client,
    token: &str,
    parent_id: &str,
    name: &str,
) -> Result<String, String> {
    if let Some(existing) = find_child(client, token, parent_id, name, true).await? {
        return Ok(existing.id);
    }
    let value = drive_json(
        client,
        token,
        reqwest::Method::POST,
        &format!("{DRIVE}/files?fields=id"),
        Some(serde_json::json!({
            "name": name,
            "mimeType": FOLDER,
            "parents": [parent_id],
        })),
    )
    .await?;
    value["id"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("无法创建 Google Drive 文件夹「{name}」"))
}

async fn ensure_dirs(
    client: &reqwest::Client,
    token: &str,
    prefixes: &[String],
) -> Result<HashMap<String, String>, String> {
    let notes = create_folder(client, token, "root", "TigerMark").await?;
    let mut ids = HashMap::new();
    ids.insert(String::new(), notes.clone());
    let mut ordered = prefixes.to_vec();
    ordered.sort();
    for prefix in ordered {
        let mut parent = notes.clone();
        let mut built = String::new();
        for part in prefix.split('/').filter(|part| !part.is_empty()) {
            if !built.is_empty() {
                built.push('/');
            }
            built.push_str(part);
            if let Some(id) = ids.get(&built) {
                parent = id.clone();
                continue;
            }
            let id = create_folder(client, token, &parent, part).await?;
            ids.insert(built.clone(), id.clone());
            parent = id;
        }
    }
    Ok(ids)
}

fn directory_prefixes<'a>(paths: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut prefixes = Vec::new();
    for path in paths {
        if let Some((parent, _)) = path.rsplit_once('/') {
            let mut acc = String::new();
            for part in parent.split('/') {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                if !prefixes.contains(&acc) {
                    prefixes.push(acc.clone());
                }
            }
        }
    }
    prefixes
}

async fn list_children(
    client: &reqwest::Client,
    token: &str,
    folder_id: &str,
    prefix: &str,
    out: &mut Vec<RemoteFile>,
    depth: u8,
) -> Result<(), String> {
    if depth > 16 {
        return Err("文件夹层级超过 16 层，这次没有继续同步。".into());
    }
    if out.len() > 5000 {
        return Err("文件超过 5000 个，这次没有继续同步。".into());
    }
    let query = format!("'{}' in parents and trashed = false", drive_quote(folder_id));
    let mut page: Option<String> = None;
    loop {
        let mut url = format!(
            "{DRIVE}/files?pageSize=1000&fields=nextPageToken,files(id,name,mimeType,size,modifiedTime)&q={}",
            encode_seg(&query)
        );
        if let Some(token) = &page {
            url.push_str("&pageToken=");
            url.push_str(&encode_seg(token));
        }
        let value = drive_json(client, token, reqwest::Method::GET, &url, None).await?;
        let list: DriveList = serde_json::from_value(value).map_err(|err| err.to_string())?;
        let next = list.next.clone();
        for file in list.files {
            if should_skip_name(&file.name) {
                continue;
            }
            let rel = if prefix.is_empty() {
                file.name.clone()
            } else {
                format!("{prefix}/{}", file.name)
            };
            if file.mime_type.as_deref() == Some(FOLDER) {
                Box::pin(list_children(client, token, &file.id, &rel, out, depth + 1)).await?;
                continue;
            }
            if file
                .mime_type
                .as_deref()
                .is_some_and(|mime| mime.starts_with("application/vnd.google-apps."))
            {
                continue;
            }
            let size = file_size(&file.size);
            if size > MAX_FILE_BYTES {
                continue;
            }
            out.push(RemoteFile {
                id: file.id,
                rel,
                size,
                modified: file.modified.as_deref().and_then(parse_rfc3339).unwrap_or(0),
            });
        }
        match next {
            Some(token) if !token.is_empty() => page = Some(token),
            _ => break,
        }
    }
    Ok(())
}

async fn upload_resumable(
    client: &reqwest::Client,
    token: &str,
    method: reqwest::Method,
    url: &str,
    meta: serde_json::Value,
    bytes: Vec<u8>,
) -> Result<i64, String> {
    let start = client
        .request(method, url)
        .bearer_auth(token)
        .header("content-type", "application/json; charset=UTF-8")
        .header("x-upload-content-type", "application/octet-stream")
        .header("x-upload-content-length", bytes.len().to_string())
        .json(&meta)
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = start.status().as_u16();
    let location = start
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !(200..300).contains(&status) {
        let text = start.text().await.unwrap_or_default();
        return Err(api_error(status, &text));
    }
    if location.is_empty() {
        return Err("Google Drive 没有返回上传地址".into());
    }
    let response = client
        .put(location)
        .bearer_auth(token)
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok(value["modifiedTime"]
        .as_str()
        .and_then(parse_rfc3339)
        .unwrap_or(0))
}

async fn upload_new(
    client: &reqwest::Client,
    token: &str,
    parent_id: &str,
    name: &str,
    bytes: Vec<u8>,
) -> Result<i64, String> {
    if bytes.len() > 5 * 1024 * 1024 {
        return upload_resumable(
            client,
            token,
            reqwest::Method::POST,
            &format!("{UPLOAD}/files?uploadType=resumable&fields=modifiedTime"),
            serde_json::json!({ "name": name, "parents": [parent_id] }),
            bytes,
        )
        .await;
    }
    let meta = serde_json::json!({ "name": name, "parents": [parent_id] }).to_string();
    let boundary = format!("tigermark{}", random_token()?);
    let mut body = Vec::new();
    body.extend(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").bytes());
    body.extend(meta.bytes());
    body.extend(format!("\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").bytes());
    body.extend(bytes);
    body.extend(format!("\r\n--{boundary}--").bytes());
    let response = client
        .post(format!("{UPLOAD}/files?uploadType=multipart&fields=modifiedTime"))
        .bearer_auth(token)
        .header(
            "content-type",
            format!("multipart/related; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok(value["modifiedTime"]
        .as_str()
        .and_then(parse_rfc3339)
        .unwrap_or(0))
}

async fn upload_existing(
    client: &reqwest::Client,
    token: &str,
    file_id: &str,
    bytes: Vec<u8>,
) -> Result<i64, String> {
    if bytes.len() > 5 * 1024 * 1024 {
        return upload_resumable(
            client,
            token,
            reqwest::Method::PATCH,
            &format!("{UPLOAD}/files/{file_id}?uploadType=resumable&fields=modifiedTime"),
            serde_json::json!({}),
            bytes,
        )
        .await;
    }
    let response = client
        .patch(format!(
            "{UPLOAD}/files/{file_id}?uploadType=media&fields=modifiedTime"
        ))
        .bearer_auth(token)
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok(value["modifiedTime"]
        .as_str()
        .and_then(parse_rfc3339)
        .unwrap_or(0))
}

async fn download_file(
    client: &reqwest::Client,
    token: &str,
    file_id: &str,
) -> Result<Vec<u8>, String> {
    let response = client
        .get(format!("{DRIVE}/files/{file_id}?alt=media"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|err| format!("无法连接 Google Drive：{err}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let text = response.text().await.unwrap_or_default();
        return Err(api_error(status, &text));
    }
    response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|err| err.to_string())
}

fn status_from(token: Option<StoredToken>) -> GoogleDriveStatus {
    match token {
        Some(token) if !token.refresh_token.is_empty() => GoogleDriveStatus {
            connected: true,
            enabled: token.enabled,
            account: token.account,
        },
        _ => GoogleDriveStatus {
            connected: false,
            enabled: false,
            account: String::new(),
        },
    }
}

#[tauri::command]
pub fn googledrive_status(app: AppHandle) -> Result<GoogleDriveStatus, String> {
    Ok(status_from(load_token(&app)?))
}

#[tauri::command]
pub async fn googledrive_login(app: AppHandle) -> Result<GoogleDriveStatus, String> {
    let _busy = try_busy()?;
    missing_client()?;
    let verifier = random_token()?;
    let state = random_token()?;
    let challenge = code_challenge(&verifier);
    let listener = TcpListener::bind(("127.0.0.1", AUTH_PORT))
        .await
        .map_err(|_| "登录端口 47322 被占用，请关掉占用它的程序后重试".to_string())?;
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        [
            form_pair("client_id", CLIENT_ID),
            form_pair("response_type", "code"),
            form_pair("redirect_uri", REDIRECT_URI),
            form_pair("scope", SCOPES),
            form_pair("state", &state),
            form_pair("code_challenge", &challenge),
            form_pair("code_challenge_method", "S256"),
            form_pair("access_type", "offline"),
            form_pair("prompt", "consent"),
        ]
        .join("&")
    );
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| format!("无法打开浏览器：{err}"))?;
    let code = wait_for_code(listener, &state, &app).await?;
    reveal_main(&app);
    let form = auth_form(vec![
        form_pair("client_id", CLIENT_ID),
        form_pair("grant_type", "authorization_code"),
        form_pair("code", &code),
        form_pair("redirect_uri", REDIRECT_URI),
        form_pair("code_verifier", &verifier),
    ]);
    let issued = exchange_token(form).await.map_err(|err| {
        reveal_main(&app);
        err
    })?;
    let client = http_client()?;
    let account = account_name(&client, &issued.access_token).await?;
    let stored = StoredToken {
        access_token: issued.access_token,
        refresh_token: issued.refresh_token.unwrap_or_default(),
        expires_at: now_secs() + issued.expires_in,
        account: account.clone(),
        enabled: false,
    };
    if stored.refresh_token.is_empty() {
        return Err("Google 没有返回刷新令牌。请断开后重新连接，并在授权页同意离线访问。".into());
    }
    save_token(&app, &stored)?;
    reveal_main(&app);
    Ok(GoogleDriveStatus {
        connected: true,
        enabled: false,
        account,
    })
}

#[tauri::command]
pub fn googledrive_set_enabled(app: AppHandle, enabled: bool) -> Result<GoogleDriveStatus, String> {
    let mut token = load_token(&app)?.ok_or_else(|| "请先连接 Google Drive".to_string())?;
    if token.refresh_token.is_empty() {
        return Err("请先连接 Google Drive".into());
    }
    token.enabled = enabled;
    save_token(&app, &token)?;
    Ok(status_from(Some(token)))
}

#[tauri::command]
pub fn googledrive_logout(app: AppHandle) -> Result<(), String> {
    clear_token(&app)
}

#[tauri::command]
pub async fn googledrive_sync(
    app: AppHandle,
    root_path: String,
    skip_path: Option<String>,
) -> Result<GoogleDriveSyncReport, String> {
    let _busy = try_busy()?;
    missing_client()?;
    let root = PathBuf::from(&root_path);
    if !root.is_dir() {
        return Err("请先打开一个文件夹".into());
    }
    let token = ensure_token(&app).await?;
    if !token.enabled {
        return Err("Google Drive 同步尚未开启".into());
    }
    let remote_root = "TigerMark";
    let client = http_client()?;
    let mut local_files = Vec::new();
    collect_local(&root, "", &mut local_files, 0)?;
    let folder_ids = ensure_dirs(
        &client,
        &token.access_token,
        &directory_prefixes(local_files.iter().map(|file| &file.rel)),
    )
    .await?;
    let mut remote_files = Vec::new();
    list_children(
        &client,
        &token.access_token,
        folder_ids.get("").ok_or_else(|| "缺少 Google Drive 目录".to_string())?,
        "",
        &mut remote_files,
        0,
    )
    .await?;
    let mut local_map = HashMap::new();
    for file in local_files {
        local_map.insert(file.rel.clone(), file);
    }
    let mut remote_map = HashMap::new();
    for file in remote_files {
        remote_map.insert(file.rel.clone(), file);
    }
    let mut names: Vec<String> = local_map.keys().cloned().collect();
    for name in remote_map.keys() {
        if !local_map.contains_key(name) {
            names.push(name.clone());
        }
    }
    names.sort();

    let mut uploaded = 0;
    let mut downloaded = 0;
    let mut skipped = 0;
    let mut unsaved_skipped = false;
    for name in names {
        let local = local_map.remove(&name);
        let remote = remote_map.remove(&name);
        if let Some(local_file) = local.as_ref() {
            if skip_path
                .as_deref()
                .is_some_and(|path| same_path(&local_file.path.to_string_lossy(), path))
            {
                unsaved_skipped = true;
                skipped += 1;
                continue;
            }
        }
        match decide(
            local.as_ref().map(|file| (file.modified, file.size)),
            remote.as_ref().map(|file| (file.modified, file.size)),
        ) {
            SyncAction::Skip => skipped += 1,
            SyncAction::Upload => {
                let local_file = local.ok_or_else(|| "本地文件缺失".to_string())?;
                let bytes = fs::read(&local_file.path).map_err(|err| err.to_string())?;
                let (parent_rel, file_name) = match local_file.rel.rfind('/') {
                    Some(index) => (&local_file.rel[..index], &local_file.rel[index + 1..]),
                    None => ("", local_file.rel.as_str()),
                };
                let parent_id = folder_ids
                    .get(parent_rel)
                    .ok_or_else(|| format!("缺少上级目录 {parent_rel}"))?;
                let modified = if let Some(remote_file) = remote {
                    upload_existing(&client, &token.access_token, &remote_file.id, bytes).await?
                } else {
                    upload_new(&client, &token.access_token, parent_id, file_name, bytes).await?
                };
                touch(&local_file.path, modified);
                uploaded += 1;
            }
            SyncAction::Download => {
                let remote_file = remote.ok_or_else(|| "远程文件缺失".to_string())?;
                let relative = safe_relative(&remote_file.rel)?;
                let path = root.join(relative);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
                }
                let bytes = download_file(&client, &token.access_token, &remote_file.id).await?;
                fs::write(&path, bytes).map_err(|err| err.to_string())?;
                touch(&path, remote_file.modified);
                downloaded += 1;
            }
        }
    }

    Ok(GoogleDriveSyncReport {
        account: token.account,
        folder: remote_root.to_string(),
        uploaded,
        downloaded,
        skipped,
        unsaved_skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::{drive_quote, parse_rfc3339};

    #[test]
    fn rfc3339_epoch() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
    }

    #[test]
    fn quote_escapes_apostrophe() {
        assert_eq!(drive_quote("a'b"), "a\\'b");
    }
}
