//! ログイン / トークン更新（Chromium を CDP で操作）

use std::time::Duration;

use anyhow::{anyhow, Result};
use base64::Engine as _;
use serde_json::Value;

use crate::api::{cookie_header, load_cookies, save_cookies, verify_token};
use crate::browser::Browser;
use crate::config::{Paths, APP_URL, LOGIN_URL};
use crate::say;
use crate::token;

/// トークン更新の方法
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshMethod {
    /// 保存済みの connect.sid から取得（ブラウザ不要）
    Session,
    /// セッションが切れていたので Chromium で取り直した
    Browser,
}

/// ヘッドレスでアプリを開き、API が通る auth_token を取り直す。
pub fn refresh(paths: &Paths) -> Result<String> {
    Ok(refresh_with_method(paths)?.0)
}

/// まず保存済みの `connect.sid` Cookie で `/_/` を取得し、HTML の
/// `initial-state` からトークンを取り出す（ブラウザ不要）。
/// セッションが切れている場合だけ Chromium を起動する。
pub fn refresh_with_method(paths: &Paths) -> Result<(String, RefreshMethod)> {
    if let Some(tk) = token_from_session(paths) {
        token::save(paths, &tk)?;
        return Ok((tk, RefreshMethod::Session));
    }
    if !paths.profile().exists() {
        return Err(anyhow!(crate::i18n::pick(
            "未ログインです。まず `loilonote login` を実行してください",
            "Not signed in. Run `loilonote login` first."
        )));
    }
    let mut b = Browser::launch(&paths.profile(), true)?;
    let result = (|| -> Result<(String, RefreshMethod)> {
        b.navigate(APP_URL)?;
        let tk = wait_token(&mut b, paths, Duration::from_secs(60))?.ok_or_else(|| {
            anyhow!(crate::i18n::pick(
                "auth_token を取得できませんでした。`loilonote login` でログインし直してください",
                "Could not obtain auth_token. Run `loilonote login` again."
            ))
        })?;
        token::save(paths, &tk)?;
        let cookies = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"])?;
        save_cookies(paths, &cookies)?;
        Ok((tk, RefreshMethod::Browser))
    })();
    b.close();
    result
}

/// ネットワークイベントを（最大 5 秒ずつ）待ちつつ、取れなければ
/// ブラウザの Cookie を保存して `initial-state` から取得する。
///
/// OAuth の途中で CDP のターゲットが変わるとイベントを取りこぼすため、
/// イベントだけに頼らない。
fn wait_token(b: &mut Browser, paths: &Paths, timeout: Duration) -> Result<Option<String>> {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        let left = deadline
            .saturating_duration_since(std::time::Instant::now())
            .min(Duration::from_secs(5));
        if let Some(tk) = b.wait_for_token(left, verify_token)? {
            return Ok(Some(tk));
        }
        if let Ok(cookies) = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"]) {
            // 無効なセッションで保存済み Cookie を上書きしないよう、
            // トークンが取れたときだけ保存する
            if let Some(tk) = token_from_cookie_header(&cookie_header(&cookies)) {
                save_cookies(paths, &cookies)?;
                return Ok(Some(tk));
            }
        }
    }
    Ok(None)
}

/// 保存済み Cookie でアプリの初期HTMLを取得し、`initial-state` から
/// `authToken` を取り出す（ブラウザを起動しない）
fn token_from_session(paths: &Paths) -> Option<String> {
    let cookies = load_cookies(paths);
    if cookies.is_empty() {
        return None;
    }
    token_from_cookie_header(&cookie_header(&cookies))
}

fn token_from_cookie_header(cookie: &str) -> Option<String> {
    if cookie.is_empty() {
        return None;
    }
    let http = reqwest::blocking::Client::builder()
        .user_agent(concat!("loilonote-rs/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
        .ok()?;
    let res = http.get(APP_URL).header("Cookie", cookie).send().ok()?;
    if !res.status().is_success() {
        return None;
    }
    let html = res.text().ok()?;
    let tk = extract_auth_token(&html)?;
    verify_token(&tk).then_some(tk)
}

/// `<script id="initial-state" data-json="...">` から authToken を取り出す。
///
/// 値は「URLエンコード → Base64 → URLエンコードされた JSON」の二重構造。
fn extract_auth_token(html: &str) -> Option<String> {
    let at = html.find("id=\"initial-state\"")?;
    let rest = &html[at..];
    let start = rest.find("data-json=\"")? + "data-json=\"".len();
    let rest = &rest[start..];
    let end = rest.find('"')?;
    let encoded = &rest[..end];

    let b64 = percent_decode(encoded).ok()?;
    let raw = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let json = percent_decode(std::str::from_utf8(&raw).ok()?).ok()?;
    let state: Value = serde_json::from_str(&json).ok()?;
    state
        .get("authToken")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

fn timeout_label(secs: u64) -> String {
    if secs < 60 {
        if crate::i18n::is_en() {
            format!("{secs}s")
        } else {
            format!("{secs}秒")
        }
    } else if crate::i18n::is_en() {
        format!("{} min", secs.div_ceil(60))
    } else {
        format!("{}分", secs.div_ceil(60))
    }
}

fn percent_decode(s: &str) -> Result<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(anyhow!(crate::i18n::pick(
                    "% の後が足りません",
                    "Incomplete percent escape"
                )));
            }
            out.push(hex(bytes[i + 1])? * 16 + hex(bytes[i + 2])?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|e| {
        anyhow!(
            crate::i18n::pick("URLデコードに失敗: ", "URL decode failed: ").to_string()
                + &e.to_string()
        )
    })
}

fn hex(c: u8) -> Result<u8> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(anyhow!(format!(
            "{}{}",
            crate::i18n::pick("16進数ではありません: ", "Not a hex digit: "),
            c as char
        ))),
    }
}

/// ブラウザを開いて人間にログインしてもらい、完了を検知して保存する
pub fn login(paths: &Paths) -> Result<String> {
    paths.ensure()?;

    println!("─────────────────────────────────────────────");
    if crate::i18n::is_en() {
        println!(" Sign in with Chromium (Google Chrome is not required).");
        println!();
        println!("   - Google     ... choose your school Google account");
        println!("   - LoiLoNote  ... school ID / user ID / password");
        println!("   - Microsoft");
        println!();
        println!(" Login URL: {LOGIN_URL}");
    } else {
        println!(" Chromium でログインしてください（Chrome のインストールは不要）。");
        println!();
        println!("   ・Google でログイン  … 学校の Google アカウントを選択");
        println!("   ・ロイロでログイン  … 学校ID / ユーザーID / パスワード");
        println!("   ・Microsoft でログイン");
        println!();
        println!(" ログインURL: {LOGIN_URL}");
    }
    let timeout = std::env::var("LOILONOTE_LOGIN_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(600);

    if crate::i18n::is_en() {
        println!(
            " The token is saved automatically after sign-in (timeout: {}). Ctrl+C to abort.",
            timeout_label(timeout)
        );
    } else {
        println!(
            " ログインを検知すると自動で保存します（最大{}）。中止は Ctrl+C。",
            timeout_label(timeout)
        );
    }
    println!("─────────────────────────────────────────────");

    if crate::i18n::is_en() {
        println!(" Opening the browser...");
    } else {
        println!(" ブラウザを開いています…");
    }
    let mut b = Browser::launch(&paths.profile(), false)?;

    let result = (|| -> Result<String> {
        b.navigate(LOGIN_URL)?;
        if crate::i18n::is_en() {
            println!(
                " Waiting for sign-in (timeout: {})...",
                timeout_label(timeout)
            );
        } else {
            println!(
                " 認証完了を確認しています…（最大{}）",
                timeout_label(timeout)
            );
        }
        let tk = wait_token(&mut b, paths, Duration::from_secs(timeout))?.ok_or_else(|| {
            anyhow!(crate::i18n::pick(
                "ログインを検知できませんでした（タイムアウト）",
                "Sign-in was not detected (timeout)"
            ))
        })?;
        token::save(paths, &tk)?;
        let cookies = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"])?;
        save_cookies(paths, &cookies)?;
        Ok(tk)
    })();
    b.close();
    let tk = result?;

    println!();
    if crate::i18n::is_en() {
        println!("✔ Signed in (verified against the API).");
        println!(
            "  token: {}... (valid about 24h, auto-refresh)",
            &tk[..tk.len().min(6)]
        );
        println!("  saved to: {}", paths.home.display());
        println!();
        println!("Try:");
    } else {
        println!("✔ ログインを検知しました（API で認証を確認済み）。");
        println!(
            "  token : {}…（約24時間有効・自動更新）",
            &tk[..tk.len().min(6)]
        );
        println!("  保存先: {}", paths.home.display());
        println!();
        println!("次のコマンドで試せます:");
    }
    println!("  loilonote courses");
    println!("  loilonote notes <courseId>");
    println!("  loilonote read <noteId>");
    Ok(tk)
}

/// 現在のログイン状態（セッション / トークン / API）
pub fn status(paths: &Paths) -> Result<bool> {
    let cookies = load_cookies(paths);
    let session = cookies
        .iter()
        .find(|c| c.get("name").and_then(|v| v.as_str()) == Some("connect.sid"));
    match session {
        Some(c) => {
            let left = c
                .get("expires")
                .and_then(|v| v.as_f64())
                .map(|e| {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    ((e - now) / 86_400.0).max(0.0).round() as i64
                })
                .unwrap_or(-1);
            if left >= 0 {
                say!(
                    "✓ セッションCookie: あり（connect.sid・残り約 {left} 日）",
                    "✓ Session cookie: present (connect.sid, about {left} days left)"
                );
            } else {
                say!(
                    "✓ セッションCookie: あり（connect.sid）",
                    "✓ Session cookie: present (connect.sid)"
                );
            }
        }
        None => say!(
            "✗ セッションCookie: なし（`loilonote login` が必要）",
            "✗ Session cookie: none (run `loilonote login`)"
        ),
    }

    // キャッシュ → ダメならセッションから静かに取り直す
    let mut tk = token::load(paths).filter(|t| verify_token(t));
    if tk.is_none() {
        if let Some(t) = token_from_session(paths) {
            token::save(paths, &t)?;
            say!(
                "✓ auth_token: セッションから取得して更新",
                "✓ auth_token: refreshed from the session"
            );
            tk = Some(t);
        } else {
            say!(
                "✗ auth_token: 取得できません（`loilonote login`）",
                "✗ auth_token: unavailable (run `loilonote login`)"
            );
        }
    } else {
        say!("✓ auth_token: キャッシュあり", "✓ auth_token: cached");
    }

    match &tk {
        Some(t) => {
            say!(
                "✓ API接続: 成功（token: {}…）",
                "✓ API: reachable (token: {}...)",
                &t[..t.len().min(6)]
            );
            say!(
                "→ ブラウザなしで操作できます",
                "→ You can use the CLI without a browser"
            );
            Ok(true)
        }
        None => {
            say!("✗ API接続: 未確認", "✗ API: not verified");
            Ok(false)
        }
    }
}

/// 保存済み Cookie だけを使う（ブラウザは起動しない）
pub fn saved_cookie_header(paths: &Paths) -> Option<String> {
    let h = cookie_header(&load_cookies(paths));
    if h.is_empty() {
        None
    } else {
        Some(h)
    }
}

/// whoami 用の Cookie ヘッダ（保存済み → プロファイルから再取得して保存）
pub fn cookies_for_api(paths: &Paths) -> Result<String> {
    let saved = cookie_header(&load_cookies(paths));
    if !saved.is_empty() {
        return Ok(saved);
    }
    let mut b = Browser::launch(&paths.profile(), true)?;
    let result = (|| -> Result<String> {
        let cookies = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"])?;
        save_cookies(paths, &cookies)?;
        Ok(cookie_header(&cookies))
    })();
    b.close();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;

    fn encode_state(json: &str) -> String {
        let inner = json
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect::<String>();
        let b64 = STANDARD.encode(inner);
        b64.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    #[test]
    fn extracts_token_from_initial_state() {
        let encoded = encode_state(r#"{"authToken":"abc123","userInfo":{}}"#);
        let html =
            format!(r#"<html><script id="initial-state" data-json="{encoded}"></script></html>"#);
        assert_eq!(extract_auth_token(&html).as_deref(), Some("abc123"));
    }

    #[test]
    fn rejects_missing_initial_state() {
        assert!(extract_auth_token("<html>login</html>").is_none());
    }

    #[test]
    fn labels_timeouts() {
        assert_eq!(timeout_label(1), "1秒");
        assert_eq!(timeout_label(60), "1分");
        assert_eq!(timeout_label(61), "2分");
        assert_eq!(timeout_label(3600), "60分");
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("%7B%22a%22%3A1%7D").unwrap(), r#"{"a":1}"#);
        assert!(percent_decode("%2").is_err());
    }
}
