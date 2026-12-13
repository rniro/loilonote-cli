//! Chromium を CDP（DevTools Protocol）で操作し、auth_token と Cookie を取り出す。
//!
//! Playwright は使わない。Chromium を `--remote-debugging-port=0` で起動し、
//! `DevToolsActivePort` に書かれたポートの WebSocket に繋いで
//! `Network.requestWillBeSent` を読む。

use std::io::Read;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n;

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};

pub struct Browser {
    child: Child,
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl Browser {
    pub fn launch(profile: &Path, headless: bool) -> Result<Self> {
        let exe = find_chromium()?;
        std::fs::create_dir_all(profile)?;
        let port_file = profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);

        let mut cmd = Command::new(&exe);
        if headless {
            cmd.arg("--headless=new");
        }
        cmd.arg(format!("--user-data-dir={}", profile.display()))
            .arg("--remote-debugging-port=0")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--no-sandbox")
            .arg("--disable-background-networking")
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd.spawn().with_context(|| {
            if i18n::is_en() {
                format!("Cannot launch Chromium: {}", exe.display())
            } else {
                format!("Chromium を起動できません: {}", exe.display())
            }
        })?;
        let port = wait_port(&port_file, Duration::from_secs(25))?;
        let ws_url = page_ws_url(port)?;
        let (mut ws, _) = connect(&ws_url).with_context(|| {
            if i18n::is_en() {
                format!("Cannot connect to CDP: {ws_url}")
            } else {
                format!("CDP に接続できません: {ws_url}")
            }
        })?;
        if let MaybeTlsStream::Plain(s) = ws.get_mut() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(250)));
        }

        let mut b = Browser {
            child,
            ws,
            next_id: 0,
        };
        b.send("Network.enable", json!({}))?;
        b.send("Page.enable", json!({}))?;
        Ok(b)
    }

    fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.next_id += 1;
        let id = self.next_id;
        let msg = json!({ "id": id, "method": method, "params": params });
        self.ws.send(Message::Text(msg.to_string()))?;
        Ok(id)
    }

    /// タイムアウト時は Ok(None)
    fn try_read(&mut self) -> Result<Option<Value>> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(t)) => return Ok(Some(serde_json::from_str(t.as_str())?)),
                Ok(Message::Binary(_))
                | Ok(Message::Ping(_))
                | Ok(Message::Pong(_))
                | Ok(Message::Frame(_)) => continue,
                Ok(Message::Close(_)) => return Ok(None),
                Err(tungstenite::Error::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.send(method, params)?;
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(msg) = self.try_read()? {
                if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    if let Some(err) = msg.get("error") {
                        return Err(anyhow!("CDP {method}: {err}"));
                    }
                    return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
        Err(anyhow!(if i18n::is_en() {
            format!("CDP {method} timed out")
        } else {
            format!("CDP {method} がタイムアウトしました")
        }))
    }

    pub fn navigate(&mut self, url: &str) -> Result<()> {
        self.request(
            "Page.navigate",
            json!({ "url": url }),
            Duration::from_secs(15),
        )?;
        Ok(())
    }

    pub fn cookies(&mut self, urls: &[&str]) -> Result<Vec<Value>> {
        let res = self.request(
            "Network.getCookies",
            json!({ "urls": urls }),
            Duration::from_secs(10),
        )?;
        Ok(res
            .get("cookies")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// `n.loilo.tv` へのリクエストから auth_token を拾い、`verify` が通ったものを返す
    pub fn wait_for_token<F>(&mut self, timeout: Duration, verify: F) -> Result<Option<String>>
    where
        F: Fn(&str) -> bool,
    {
        let deadline = Instant::now() + timeout;
        let mut seen: Vec<String> = Vec::new();
        while Instant::now() < deadline {
            match self.try_read()? {
                Some(msg) => {
                    if msg.get("method").and_then(|m| m.as_str())
                        != Some("Network.requestWillBeSent")
                    {
                        continue;
                    }
                    let url = msg
                        .pointer("/params/request/url")
                        .and_then(|u| u.as_str())
                        .unwrap_or_default();
                    if !url.starts_with(crate::config::API) {
                        continue;
                    }
                    if let Some(tk) = extract_token(url) {
                        if !seen.contains(&tk) {
                            seen.push(tk);
                        }
                    }
                }
                None => {
                    for tk in &seen {
                        if verify(tk) {
                            return Ok(Some(tk.clone()));
                        }
                    }
                }
            }
        }
        for tk in &seen {
            if verify(tk) {
                return Ok(Some(tk.clone()));
            }
        }
        Ok(None)
    }

    pub fn close(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn extract_token(s: &str) -> Option<String> {
    let idx = s.find("auth_token=")? + "auth_token=".len();
    let rest = &s[idx..];
    let end = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        Some(rest[..end].to_string())
    }
}

fn wait_port(port_file: &Path, timeout: Duration) -> Result<u16> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(mut f) = std::fs::File::open(port_file) {
            let mut s = String::new();
            if f.read_to_string(&mut s).is_ok() {
                if let Some(line) = s.lines().next() {
                    if let Ok(p) = line.trim().parse::<u16>() {
                        return Ok(p);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    Err(anyhow!(if i18n::is_en() {
        format!(
            "Chromium's debug port did not open ({})",
            port_file.display()
        )
    } else {
        format!(
            "Chromium のデバッグポートが開きませんでした（{}）",
            port_file.display()
        )
    }))
}

fn page_ws_url(port: u16) -> Result<String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;
    let base = format!("http://127.0.0.1:{port}");

    for _ in 0..40 {
        if let Ok(res) = client.get(format!("{base}/json/list")).send() {
            if let Ok(list) = res.json::<Value>() {
                if let Some(arr) = list.as_array() {
                    if let Some(url) = arr
                        .iter()
                        .filter(|t| t.get("type").and_then(|v| v.as_str()) == Some("page"))
                        .find_map(|t| t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()))
                    {
                        return Ok(url.to_string());
                    }
                }
            }
            // ページが無ければ作る（Chromium は PUT のみ受け付ける）
            let _ = client.put(format!("{base}/json/new?about:blank")).send();
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(anyhow!(i18n::pick(
        "CDP のページが見つかりませんでした",
        "No CDP page was found"
    )))
}

/// Playwright 同梱の Chromium などを探す（Google Chrome は既定では使わない）
pub fn find_chromium() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("LOILONOTE_BROWSER") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Ok(p);
        }
        return Err(anyhow!(if i18n::is_en() {
            format!("LOILONOTE_BROWSER path does not exist: {}", p.display())
        } else {
            format!("LOILONOTE_BROWSER のパスが存在しません: {}", p.display())
        }));
    }

    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let cache = PathBuf::from(home).join("Library/Caches/ms-playwright");
        if let Ok(rd) = std::fs::read_dir(&cache) {
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().starts_with("chromium-"))
                        .unwrap_or(false)
                })
                .collect();
            dirs.sort();
            for dir in dirs {
                for rel in [
                    "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
                    "chrome-mac/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
                    "chrome-mac-arm64/Chromium.app/Contents/MacOS/Chromium",
                    "chrome-mac/Chromium.app/Contents/MacOS/Chromium",
                ] {
                    let p = dir.join(rel);
                    if p.exists() {
                        cands.push(p);
                    }
                }
            }
        }
    }
    for p in [
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/opt/homebrew/bin/chromium",
        "/usr/local/bin/chromium",
        "/usr/bin/chromium",
    ] {
        let pb = PathBuf::from(p);
        if pb.exists() {
            cands.push(pb);
        }
    }

    cands.into_iter().next().ok_or_else(|| {
        anyhow!(
            i18n::pick(
                "Chromium が見つかりません。`npx playwright-core install chromium` を実行するか、LOILONOTE_BROWSER で実行ファイルを指定してください",
                "Chromium was not found. Run `npx playwright-core install chromium`, or set LOILONOTE_BROWSER to the executable"
            )
        )
    })
}
