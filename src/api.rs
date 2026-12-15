//! ロイロノート API クライアント（読み書き）

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::{Paths, API};
use crate::i18n;
use crate::note::{
    build_note, make_card, make_device_id, make_empty_body, make_header, parse_note,
    rebuild_tree_states, Note,
};
use crate::safety;
use crate::{auth, fail, value_text};

#[derive(Debug, Clone, Deserialize)]
pub struct Me {
    pub id: Option<Value>,
    pub name: Option<String>,
    pub username: Option<String>,
}

impl Me {
    pub fn id_str(&self) -> Option<String> {
        self.id.as_ref().and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Course {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
}

pub struct Api {
    http: reqwest::blocking::Client,
    token: String,
}

impl Api {
    pub fn new(token: impl Into<String>) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .user_agent(concat!("loilonote-rs/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self {
            http,
            token: token.into(),
        })
    }

    fn url(&self, path: &str) -> String {
        let sep = if path.contains('?') { '&' } else { '?' };
        format!("{API}{path}{sep}auth_token={}", self.token)
    }

    fn get(&self, path: &str) -> Result<reqwest::blocking::Response> {
        // 429 / 503 は Retry-After を尊重して最大2回まで再試行する
        let mut attempt = 0;
        let res = loop {
            let res = self.http.get(self.url(path)).send()?;
            let status = res.status();
            if matches!(status.as_u16(), 429 | 503) && attempt < 2 {
                let wait = retry_after(&res).unwrap_or(Duration::from_secs(2));
                attempt += 1;
                std::thread::sleep(wait.min(Duration::from_secs(30)));
                continue;
            }
            break res;
        };
        let status = res.status();
        if !status.is_success() {
            let body: String = res.text().unwrap_or_default().chars().take(160).collect();
            return Err(anyhow!(
                "HTTP {} {}{}",
                status.as_u16(),
                path.split('?').next().unwrap_or(path),
                if body.trim().is_empty() {
                    String::new()
                } else {
                    format!(" — {}", body.trim())
                }
            ));
        }
        Ok(res)
    }

    pub fn get_json(&self, path: &str) -> Result<Value> {
        self.get(path)?.json().context(i18n::pick(
            "JSON の解析に失敗しました",
            "Failed to parse JSON",
        ))
    }

    pub fn get_bytes(&self, path: &str) -> Result<Vec<u8>> {
        Ok(self.get(path)?.bytes()?.to_vec())
    }

    pub fn list_courses(&self) -> Result<Vec<Course>> {
        let d = self.get_json("/api/courses/v3")?;
        let groups = d.get("courses").or_else(|| d.get("data")).unwrap_or(&d);
        let groups = match groups.as_array() {
            Some(g) => g,
            None => return Ok(Vec::new()),
        };
        let mut out = Vec::new();
        for g in groups {
            let group_name = g.get("user_group_name").and_then(|n| n.as_str());
            let list: Vec<&Value> = match g.get("courses").and_then(|c| c.as_array()) {
                Some(list) => list.iter().collect(),
                None => vec![g],
            };
            for c in list {
                if let Some(id) = c.get("course_id") {
                    out.push(Course {
                        id: id
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| id.to_string()),
                        name: c
                            .get("name")
                            .and_then(|n| n.as_str())
                            .unwrap_or_else(|| i18n::pick("(無名)", "(untitled)"))
                            .to_string(),
                        group: group_name.map(str::to_string),
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn list_notes(&self, course_id: &str) -> Result<Vec<Value>> {
        let d = self.get_json(&format!(
            "/api/notes/v2?course_id={course_id}&order_by=update_time_desc"
        ))?;
        Ok(d.get("notes")
            .and_then(|n| n.as_array())
            .cloned()
            .unwrap_or_default())
    }

    pub fn download_note_raw(&self, note_id: &str) -> Result<Vec<u8>> {
        self.get_bytes(&format!("/api/notes/{note_id}"))
    }

    pub fn download_note(&self, note_id: &str) -> Result<Note> {
        parse_note(&self.download_note_raw(note_id)?)
    }

    fn upload(&self, fields: &[(&str, String)], zip: Vec<u8>) -> Result<Value> {
        let part = reqwest::blocking::multipart::Part::bytes(zip)
            .file_name("note.lnnote")
            .mime_str("application/zip")?;
        let mut form = reqwest::blocking::multipart::Form::new();
        for (k, v) in fields {
            form = form.text((*k).to_string(), v.clone());
        }
        form = form.part("data", part);

        let res = self
            .http
            .post(self.url("/api/notes/upload"))
            .multipart(form)
            .send()?;
        let status = res.status();
        let text = res.text().unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!(
                "HTTP {} /api/notes/upload — {}",
                status.as_u16(),
                text.chars().take(200).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// 新規ノート（cards: テキストの配列）
    pub fn create_note(
        &self,
        course_id: &str,
        name: &str,
        texts: &[String],
        me: Option<&Me>,
    ) -> Result<Value> {
        safety::check_write("ノート作成", "create note")?;
        let author = me.and_then(|m| m.id_str().zip(m.name.clone()));
        let author_ref = author.as_ref().map(|(id, n)| (id.as_str(), n.as_str()));

        let mut body = make_empty_body();
        let frames: Vec<Value> = if texts.is_empty() {
            vec![make_card("", "title", author_ref, 0)]
        } else {
            texts
                .iter()
                .enumerate()
                .map(|(i, t)| make_card(t, "title", author_ref, i))
                .collect()
        };
        body["data"]["frames"] = Value::Array(frames);
        rebuild_tree_states(&mut body);

        let header = make_header(author_ref.map(|(id, _)| id), Some(&make_device_id()));
        let zip = build_note("3", &header, &body)?;

        let mut fields: Vec<(&str, String)> =
            vec![("name", name.to_string()), ("version", "3".to_string())];
        if !course_id.is_empty() && course_id != "self-study" {
            fields.push(("course_id", course_id.to_string()));
        }
        self.upload(&fields, zip)
    }

    /// 既存ノートを書き換える（必ずバックアップを取る・version +1）
    pub fn update_note<F>(
        &self,
        note_id: &str,
        course_id: &str,
        paths: &Paths,
        force: bool,
        mutate: F,
    ) -> Result<String>
    where
        F: FnOnce(&mut Value) -> Result<()>,
    {
        safety::check_write("ノート更新", "update note")?;
        let raw = self.download_note_raw(note_id)?;
        let note = parse_note(&raw)?;
        check_authors(paths, self, &note.body, force)?;
        let backup = backup_note(paths, note_id, &raw)?;
        let mut body = note.body;

        mutate(&mut body)?;
        rebuild_tree_states(&mut body);

        let v: i64 = note.version.parse().unwrap_or(3);
        let next = (v + 1).to_string();
        let header = note
            .header
            .unwrap_or_else(|| make_header(None, Some(&make_device_id())));
        let zip = build_note(&next, &header, &body)?;

        let mut fields: Vec<(&str, String)> =
            vec![("id", note_id.to_string()), ("version", next.clone())];
        if !course_id.is_empty() && course_id != "self-study" {
            fields.push(("course_id", course_id.to_string()));
        }
        self.upload(&fields, zip)?;
        Ok(backup)
    }

    pub fn rename(&self, note_id: &str, name: &str) -> Result<Value> {
        safety::check_write("名前変更", "rename")?;
        let form = reqwest::blocking::multipart::Form::new()
            .text("id", note_id.to_string())
            .text("name", name.to_string());
        let res = self
            .http
            .post(self.url(&format!("/api/notes/{note_id}/rename")))
            .multipart(form)
            .send()?;
        let status = res.status();
        let text = res.text().unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!(
                "HTTP {} {} ",
                status.as_u16(),
                text.chars().take(160).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    pub fn delete(&self, note_id: &str) -> Result<()> {
        safety::check_write("ノート削除", "delete")?;
        let res = self
            .http
            .delete(self.url(&format!("/api/notes/{note_id}")))
            .send()?;
        let status = res.status();
        if !status.is_success() {
            let body: String = res.text().unwrap_or_default().chars().take(160).collect();
            return Err(anyhow!(if i18n::is_en() {
                format!("HTTP {} delete failed: {}", status.as_u16(), body.trim())
            } else {
                format!("HTTP {} 削除失敗 {}", status.as_u16(), body.trim())
            }));
        }
        Ok(())
    }

    /// Cookie と auth_token でユーザー情報を取る（`app_id` は push 用）
    pub fn whoami(&self, cookie_header: &str) -> Result<Option<Me>> {
        let res = self
            .http
            .post(format!("{API}/api/apps/authenticate"))
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded;charset=UTF-8",
            )
            .header("Origin", "https://loilonote.app")
            .header("Referer", "https://loilonote.app/")
            .header("Cookie", cookie_header)
            .body(format!("app_id=loilonote-push&auth_token={}", self.token))
            .send()?;
        if !res.status().is_success() {
            return Ok(None);
        }
        let d: Value = res.json().unwrap_or(Value::Null);
        if d.is_null() {
            return Ok(None);
        }
        Ok(Some(Me {
            id: d.get("user_id").cloned(),
            name: d
                .get("display_name")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            username: d
                .get("username")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        }))
    }

    // ---------------- 提出物 ----------------

    /// `/api/courses/{id}/submissions/v2` の `submissions`
    pub fn list_submissions(&self, course_id: &str) -> Result<Vec<Value>> {
        let d = self.get_json(&format!(
            "/api/courses/{course_id}/submissions/v2?limit=100"
        ))?;
        Ok(d.get("submissions")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    // ---------------- 授業の詳細（資料箱） ----------------

    pub fn course_detail(&self, course_id: &str) -> Result<Value> {
        let d = self.get_json(&format!("/api/courses/{course_id}"))?;
        Ok(d.get("course").cloned().unwrap_or(d))
    }

    pub fn document_contents(&self, group_id: &str) -> Result<Value> {
        self.get_json(&format!("/api/document_groups/{group_id}/contents"))
    }

    /// 資料箱を再帰的にたどる（最大 4 階層）
    pub fn materials_tree(&self, course_id: &str) -> Result<Vec<MaterialNode>> {
        let course = self.course_detail(course_id)?;
        let dg = course
            .get("document_groups")
            .cloned()
            .unwrap_or(Value::Null);

        let mut roots: Vec<String> = Vec::new();
        let has_common = dg
            .get("common_group_has_contents")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if has_common {
            if let Some(id) = dg.get("common_group_id").and_then(|v| v.as_str()) {
                roots.push(id.to_string());
            }
        }
        if let Some(arr) = dg.get("class_group_ids").and_then(|v| v.as_array()) {
            for g in arr {
                if let Some(id) = g.get("id").and_then(|v| v.as_str()) {
                    roots.push(id.to_string());
                }
            }
        }

        let mut out = Vec::new();
        for r in roots {
            if let Some(node) = self.walk_material(&r, 0)? {
                out.push(node);
            }
        }
        Ok(out)
    }

    fn walk_material(&self, group_id: &str, depth: usize) -> Result<Option<MaterialNode>> {
        if depth > 4 {
            return Ok(None);
        }
        let cont = match self.document_contents(group_id) {
            Ok(c) => c,
            Err(_) => return Ok(None),
        };
        let documents = cont
            .get("documents")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut children = Vec::new();
        if let Some(subs) = cont.get("subfolders").and_then(|v| v.as_array()) {
            for s in subs {
                if let Some(id) = s.get("id").and_then(|v| v.as_str()) {
                    if let Some(node) = self.walk_material(id, depth + 1)? {
                        children.push(node);
                    }
                }
            }
        }

        Ok(Some(MaterialNode {
            id: group_id.to_string(),
            name: cont
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            documents,
            children,
        }))
    }

    // ---------------- タイムライン ----------------

    pub fn timeline(&self, course_id: &str, count: u32) -> Result<Vec<Value>> {
        let d = self.get_json(&format!(
            "/api/courses/{course_id}/timeline_entries?count={count}"
        ))?;
        Ok(d.get("entries")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    // ---------------- 資料（.lnfragment） ----------------

    pub fn download_document(&self, doc_id: &str) -> Result<Vec<u8>> {
        self.get_bytes(&format!("/api/documents/{doc_id}"))
    }

    /// カード内のファイル（`content.asset.remote_id`）をダウンロードする
    pub fn download_asset(&self, remote_id: &str) -> Result<Vec<u8>> {
        self.get_bytes(&format!("/api/assets/{remote_id}"))
    }

    // ---------------- 提出 ----------------

    /// サムネイルなどのファイルをアップロードし、`{ id, ... }` を返す
    pub fn upload_generic_file(&self, bytes: Vec<u8>, extension: &str) -> Result<Value> {
        safety::check_write("ファイル送信", "upload")?;
        let res = self
            .http
            .post(format!(
                "{API}/api/generic_files?extension={extension}&auth_token={}",
                self.token
            ))
            .header("Content-Type", "image/png")
            .body(bytes)
            .send()?;
        let status = res.status();
        let text = res.text().unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!(
                "HTTP {} /api/generic_files — {}",
                status.as_u16(),
                text.chars().take(200).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// `.lnfragment` とサムネイルを提出する
    pub fn submit(
        &self,
        course_id: &str,
        submission_number: &str,
        fragment: Vec<u8>,
        thumbnails: &Value,
    ) -> Result<Value> {
        safety::check_write("提出", "submit")?;
        let part = reqwest::blocking::multipart::Part::bytes(fragment)
            .file_name("document.lnfragment")
            .mime_str("application/octet-stream")?;
        let form = reqwest::blocking::multipart::Form::new()
            .part("data", part)
            .text("thumbnails", thumbnails.to_string())
            .text("annotation_thumbnails", "[]");

        let res = self
            .http
            .post(self.url(&format!(
                "/api/courses/{course_id}/submissions/{submission_number}/v2"
            )))
            .multipart(form)
            .send()?;
        let status = res.status();
        let text = res.text().unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!(
                "HTTP {} /api/courses/{course_id}/submissions/{submission_number}/v2 — {}",
                status.as_u16(),
                text.chars().take(300).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }
}

/// 資料箱のノード
#[derive(Debug, Clone)]
pub struct MaterialNode {
    pub id: String,
    pub name: Option<String>,
    pub documents: Vec<Value>,
    pub children: Vec<MaterialNode>,
}

/// カードの作者 `{id: name}` を集める
pub fn author_ids(body: &Value) -> std::collections::BTreeMap<String, String> {
    let mut authors = std::collections::BTreeMap::new();
    for f in body
        .pointer("/data/frames")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        let a = f.pointer("/metadata/author");
        let id = a
            .and_then(|a| a.get("id"))
            .map(value_text)
            .unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let name = a
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        authors.insert(id, name);
    }
    authors
}

/// ノートに他のユーザーのカードが含まれていないか確認する。
///
/// - 複数の作者がいるノートは `--force` がない限り拒否
/// - 自分のIDが分かる場合は、単一作者でも自分以外なら拒否
pub fn check_authors(
    paths: &Paths,
    api: &Api,
    body: &serde_json::Value,
    force: bool,
) -> Result<()> {
    if force {
        return Ok(());
    }
    let authors = author_ids(body);

    let me = whoami_quiet(paths, api);
    if authors.len() > 1 {
        let list = authors
            .iter()
            .map(|(id, name)| format!("{name}({id})"))
            .collect::<Vec<_>>()
            .join(", ");
        fail!(
            "他のユーザーのカードを含むノートです: {list}。変更するには --force を付けてください",
            "This note contains cards by other users: {list}. Add --force to modify it"
        );
    }
    if let (Some((me_id, me_name)), Some((id, name))) = (me, authors.iter().next()) {
        if *id != me_id {
            fail!(
                "自分（{me_name}）のノートではありません: {name}({id})。変更するには --force を付けてください",
                "This note does not belong to you ({me_name}): {name}({id}). Add --force to modify it"
            );
        }
    }
    Ok(())
}

/// 自分（ユーザーID・名前）を取得できれば返す。ブラウザは起動しない。
fn whoami_quiet(paths: &Paths, api: &Api) -> Option<(String, String)> {
    let cookies = auth::saved_cookie_header(paths)?;
    let me = api.whoami(&cookies).ok()??;
    let id = me.id_str()?;
    let name = me.name.or(me.username).unwrap_or_default();
    Some((id, name))
}

/// `Retry-After`（秒）を読む
fn retry_after(res: &reqwest::blocking::Response) -> Option<Duration> {
    res.headers()
        .get("retry-after")?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

/// 元の `.lnnote` を `~/.loilonote/backups/` に保存する
pub fn backup_note(paths: &Paths, note_id: &str, bytes: &[u8]) -> Result<String> {
    std::fs::create_dir_all(paths.backups())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file = paths.backups().join(format!("{note_id}-{stamp}.lnnote"));
    std::fs::write(&file, bytes)?;
    Ok(file.display().to_string())
}

/// トークンが API で通るか
pub fn verify_token(token: &str) -> bool {
    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    else {
        return false;
    };
    match client
        .get(format!("{API}/api/courses/v3?auth_token={token}"))
        .send()
    {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    }
}

/// Cookie の配列を `name=value; ...` に
pub fn cookie_header(cookies: &[Value]) -> String {
    cookies
        .iter()
        .filter(|c| {
            c.get("domain")
                .and_then(|d| d.as_str())
                .map(|d| d.contains("loilo"))
                .unwrap_or(false)
        })
        .filter_map(|c| {
            let name = c.get("name").and_then(|v| v.as_str())?;
            let value = c.get("value").and_then(|v| v.as_str())?;
            Some(format!("{name}={value}"))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn save_cookies(paths: &Paths, cookies: &[Value]) -> Result<()> {
    let keep: Vec<&Value> = cookies
        .iter()
        .filter(|c| {
            c.get("domain")
                .and_then(|d| d.as_str())
                .map(|d| d.contains("loilo"))
                .unwrap_or(false)
        })
        .collect();
    std::fs::write(
        paths.home.join("cookies.json"),
        serde_json::to_string_pretty(&keep)?,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&paths.home, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::set_permissions(
            paths.home.join("cookies.json"),
            std::fs::Permissions::from_mode(0o600),
        );
    }
    Ok(())
}

pub fn load_cookies(paths: &Paths) -> Vec<Value> {
    std::fs::read_to_string(paths.home.join("cookies.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
        .unwrap_or_default()
}

pub fn json_note_summary(n: &Value) -> String {
    let id = match n.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(x)) => x.to_string(),
        _ => "-".to_string(),
    };
    format!(
        "{}\t{}\t{}",
        id,
        n.get("updated_at").and_then(|v| v.as_str()).unwrap_or("-"),
        n.get("name").and_then(|v| v.as_str()).unwrap_or("-"),
    )
}

pub fn note_json(note: &Note, note_id: &str) -> Value {
    let cards = crate::note::cards_of(&note.body);
    json!({
        "noteId": note_id,
        "version": note.version,
        "cards": cards.iter().map(|c| json!({
            "index": c.index,
            "id": c.id,
            "type": c.kind,
            "author": c.author,
            "texts": c.texts,
            "otherGadgets": c.other_gadgets,
            "detail": c.detail,
            "asset": c.asset.as_ref().map(|a| json!({
                "remoteId": a.remote_id,
                "extension": a.extension,
                "description": a.description,
            })),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn collects_author_ids() {
        let body = json!({ "data": { "frames": [
            { "metadata": { "author": { "id": 1, "name": "A" } } },
            { "metadata": { "author": { "id": "2", "name": "B" } } },
            { "metadata": { "author": { "id": 1, "name": "A" } } },
            { "gadgets": {} }
        ]}});
        let a = author_ids(&body);
        assert_eq!(a.len(), 2);
        assert_eq!(a.get("1").map(String::as_str), Some("A"));
        assert_eq!(a.get("2").map(String::as_str), Some("B"));
    }
}
