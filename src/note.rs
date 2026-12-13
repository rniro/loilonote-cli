//! `.lnnote`（ZIP）の解析・生成と、カード（frame）の組み立て

use std::collections::{BTreeSet, HashSet};
use std::io::{Read, Write};

use anyhow::{anyhow, Context, Result};

use crate::i18n;
use serde_json::{json, Value};

pub const FORMAT_VERSION: &str = "3.15.0.0";
pub const ELEMENT_VERSION: &str = "3";

#[derive(Debug)]
pub struct Note {
    pub version: String,
    pub header: Option<Value>,
    pub body: Value,
}

/// ZIP バイト列から `{version, header, body}` を取り出す
pub fn parse_note(bytes: &[u8]) -> Result<Note> {
    if bytes.len() < 2 || &bytes[0..2] != b"PK" {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(120)]);
        return Err(anyhow!(if i18n::is_en() {
            format!("Not a ZIP file: {}", head.trim())
        } else {
            format!("ZIP ではありません: {}", head.trim())
        }));
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .context(i18n::pick("ZIP を開けません", "Cannot open the ZIP"))?;

    let body_raw = read_entry(&mut zip, "body")?.ok_or_else(|| {
        anyhow!(i18n::pick(
            "ZIP 内に body がありません",
            "No body in the ZIP"
        ))
    })?;
    let header_raw = read_entry(&mut zip, "header")?;
    let version_raw = read_entry(&mut zip, "version")?;

    let body: Value = serde_json::from_str(&body_raw).context(i18n::pick(
        "body が JSON ではありません",
        "body is not JSON",
    ))?;
    let header = match header_raw {
        Some(h) => Some(serde_json::from_str(&h).context(i18n::pick(
            "header が JSON ではありません",
            "header is not JSON",
        ))?),
        None => None,
    };
    let version = version_raw
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| ELEMENT_VERSION.to_string());

    Ok(Note {
        version,
        header,
        body,
    })
}

fn read_entry<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Option<String>> {
    let mut f = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut s = String::new();
    f.read_to_string(&mut s).with_context(|| {
        if i18n::is_en() {
            format!("Cannot read {name}")
        } else {
            format!("{name} を読めません")
        }
    })?;
    Ok(Some(s))
}

/// `{version, header, body}` を ZIP バイト列へ
pub fn build_note(version: &str, header: &Value, body: &Value) -> Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("version", opts)?;
        w.write_all(version.as_bytes())?;
        w.start_file("header", opts)?;
        w.write_all(serde_json::to_string(header)?.as_bytes())?;
        w.start_file("body", opts)?;
        w.write_all(serde_json::to_string(body)?.as_bytes())?;
        w.finish()?;
    }
    Ok(buf.into_inner())
}

pub fn make_header(user_id: Option<&str>, device_id: Option<&str>) -> Value {
    json!({
        "format": "note",
        "format_version": FORMAT_VERSION,
        "updater": { "id": user_id, "device_id": device_id },
    })
}

pub fn make_device_id() -> String {
    format!("WEB{}-{}", 10_000_000 + rand_u32() % 90_000_000, uuid())
}

pub fn make_empty_body() -> Value {
    json!({
        "format": "note",
        "version": FORMAT_VERSION,
        // 正常なノート（公式）にある機能フラグ。無いと「未対応の機能」として開けない
        "features": ["sheet", "hangingPunctuation"],
        "data": {
            "metadata": { "created_by": "web" },
            "frames": [],
            "connections": [],
            "fold_states": [],
            "group_states": [],
            "tree_states": [],
            "pinned_items": [],
            "favorite_items": [],
        },
    })
}

/// カード（frame）を 1 枚組み立てる
pub fn make_card(text: &str, kind: &str, author: Option<(&str, &str)>, index: usize) -> Value {
    let author_json = match author {
        Some((id, name)) => json!({ "id": id, "name": name }),
        None => Value::Null,
    };
    json!({
        "id": uuid(),
        "type": kind,
        "content": {
            "backcolor": "#FFFFFFFF",
            "size": { "width": 1024, "height": 768 },
            "margins": { "left": 0, "right": 0, "bottom": 0, "top": 0 },
        },
        "metadata": {
            "position": { "left": 100 + index * 40, "top": 100 + index * 40 },
            "author": author_json,
            "duration": 0,
            "layout_size": { "width": 160, "height": 120 },
            "unlimited_recording_time": true,
        },
        "gadgets": {
            "title": {
                "text": text,
                "attributes": [
                    { "type": "font", "value": { "bold": false, "size": 30 } },
                    { "type": "paragraph_style", "value": { "line_spacing": 0 } },
                    { "type": "foreground_color", "value": "#FF000000" },
                    { "type": "language", "value": "ja-JP" },
                ],
                "attribute_ranges": [
                    { "index": 0, "range": { "location": 0, "length": text.chars().count() } },
                    { "index": 1, "range": { "location": 0, "length": text.chars().count() } },
                    { "index": 2, "range": { "location": 0, "length": text.chars().count() } },
                    { "index": 3, "range": { "location": 0, "length": text.chars().count() } },
                ],
                "forecolor": "#FF000000",
                "vertical": false,
                "h_alignment": "left",
                "v_alignment": "top",
                "font_size": 30,
                "enable_hanging_punctuation": true,
            },
            "drawn": {
                "canvas": { "width": 1024, "height": 768 },
                "thumbnailRect": { "x": 0, "y": 0, "width": 1, "height": 1 },
            },
        },
    })
}

/// `tree_states` を frames に合わせて作り直す（ロイロが要求する）
pub fn rebuild_tree_states(body: &mut Value) {
    let ids: Vec<Value> = body
        .get("data")
        .and_then(|d| d.get("frames"))
        .and_then(|f| f.as_array())
        .map(|frames| frames.iter().filter_map(|f| f.get("id").cloned()).collect())
        .unwrap_or_default();
    let states: Vec<Value> = ids
        .into_iter()
        .map(|id| json!({ "id": id, "children": [] }))
        .collect();
    if let Some(data) = body.get_mut("data").and_then(|d| d.as_object_mut()) {
        data.insert("tree_states".into(), Value::Array(states));
    }
}

#[derive(Debug, Clone)]
pub struct Card {
    pub index: usize,
    pub id: Option<String>,
    pub kind: String,
    pub author: Option<String>,
    pub texts: Vec<String>,
    pub other_gadgets: Vec<String>,
    /// カードの要約（quiz のタイトル、pdf の説明、web の URL など）
    pub detail: Option<String>,
    /// `content.asset`（PDF・画像・web などが持つファイル参照）
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub remote_id: String,
    pub extension: Option<String>,
    pub description: Option<String>,
}

/// JS 版 `cardsOf` と同じ規則でカードを並べる
pub fn cards_of(body: &Value) -> Vec<Card> {
    let frames = body
        .get("data")
        .and_then(|d| d.get("frames"))
        .and_then(|f| f.as_array())
        .cloned()
        .unwrap_or_default();

    frames
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let gadgets = f.get("gadgets").and_then(|g| g.as_object());
            let mut texts = Vec::new();
            let mut other_gadgets = Vec::new();
            if let Some(g) = gadgets {
                for key in ["title", "text", "rich_text", "text_box"] {
                    if let Some(t) = g
                        .get(key)
                        .and_then(|x| x.get("text"))
                        .and_then(|t| t.as_str())
                    {
                        if !t.trim().is_empty() {
                            texts.push(t.to_string());
                        }
                    }
                }
                for key in g.keys() {
                    if ![
                        "title",
                        "text",
                        "rich_text",
                        "text_box",
                        "drawn",
                        "bgm",
                        "sheet",
                    ]
                    .contains(&key.as_str())
                    {
                        other_gadgets.push(key.clone());
                    }
                }
            }
            let kind = f
                .get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("?")
                .to_string();
            let content = f.get("content");
            let asset = content
                .and_then(|c| c.get("asset"))
                .and_then(|a| a.get("remote_id"))
                .and_then(|id| id.as_str())
                .map(|id| Asset {
                    remote_id: id.to_string(),
                    extension: content
                        .and_then(|c| c.get("asset"))
                        .and_then(|a| a.get("extension"))
                        .and_then(|e| e.as_str())
                        .map(str::to_string),
                    description: content
                        .and_then(|c| c.get("asset"))
                        .and_then(|a| a.get("description"))
                        .and_then(|d| d.as_str())
                        .map(str::to_string),
                });

            Card {
                index,
                id: f.get("id").and_then(|i| i.as_str()).map(str::to_string),
                kind: kind.clone(),
                author: f
                    .get("metadata")
                    .and_then(|m| m.get("author"))
                    .and_then(|a| a.get("name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_string),
                texts,
                other_gadgets,
                detail: card_detail(&kind, content, asset.as_ref()),
                asset,
            }
        })
        .collect()
}

/// カードの種類ごとの要約を作る（`read` の 2 行目に出す）
fn card_detail(kind: &str, content: Option<&Value>, asset: Option<&Asset>) -> Option<String> {
    let c = content?;
    let mut parts: Vec<String> = Vec::new();

    match kind {
        "quiz" => {
            if let Some(t) = c.get("title").and_then(|v| v.as_str()) {
                if !t.trim().is_empty() {
                    parts.push(t.to_string());
                }
            }
            if let Some(n) = c.get("question_count").and_then(|v| v.as_u64()) {
                parts.push(if i18n::is_en() {
                    format!("{n} questions")
                } else {
                    format!("{n}問")
                });
            }
            if let Some(p) = c.get("preset").and_then(|v| v.as_str()) {
                parts.push(p.to_string());
            }
        }
        _ => {
            if let Some(a) = asset {
                if let Some(d) = &a.description {
                    if !d.trim().is_empty() {
                        parts.push(d.clone());
                    }
                }
                if let Some(ext) = &a.extension {
                    parts.push(ext.clone());
                }
                if let Some(page) = c.get("page_index").and_then(|v| v.as_u64()) {
                    parts.push(if i18n::is_en() {
                        format!("page {}", page + 1)
                    } else {
                        format!("{}ページ目", page + 1)
                    });
                }
            }
            if let Some(uri) = c.get("uri").and_then(|v| v.as_str()) {
                if !parts.iter().any(|p| p == uri) {
                    parts.push(uri.to_string());
                }
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(i18n::pick("・", " / ")))
    }
}

// ---------------- .lnfragment（提出・資料） ----------------

/// カード群から `features` を算出する（実機の .lnfragment と同じ規則）
pub fn compute_features(frames: &[Value]) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    set.insert("sheet".to_string());
    for f in frames {
        let kind = f.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let Some(g) = f.get("gadgets").and_then(|v| v.as_object()) else {
            continue;
        };
        if kind == "quiz" || g.contains_key("quiz") {
            set.insert("quiz".to_string());
        }
        if kind == "attendance" {
            set.insert("attendance".to_string());
        }
        if g.get("title")
            .and_then(|t| t.get("enable_hanging_punctuation"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            set.insert("hangingPunctuation".to_string());
        }
        if g.contains_key("math") || g.contains_key("math_object") || g.contains_key("mathObject") {
            set.insert("mathObject".to_string());
        }
        if g.contains_key("masking_eraser") {
            set.insert("maskingEraser".to_string());
        }
    }
    set.into_iter().collect()
}

/// `.lnnote` の body から `.lnfragment` の body を組み立てる。
///
/// `keep` を渡すとその index のカードだけを残す（None なら全部）。
pub fn build_fragment_body(note_body: &Value, keep: Option<&[usize]>) -> Value {
    let src = note_body.get("data").cloned().unwrap_or_else(|| json!({}));
    let all: Vec<Value> = src
        .get("frames")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let keep_idx: Vec<usize> = match keep {
        Some(k) => k.iter().copied().filter(|i| *i < all.len()).collect(),
        None => (0..all.len()).collect(),
    };
    let frames: Vec<Value> = keep_idx.iter().map(|i| all[*i].clone()).collect();
    let keep_ids: HashSet<&str> = frames
        .iter()
        .filter_map(|f| f.get("id").and_then(|v| v.as_str()))
        .collect();

    let id_kept = |v: &Value| -> bool {
        v.get("id")
            .and_then(|x| x.as_str())
            .map(|id| keep_ids.contains(id))
            .unwrap_or(false)
    };

    let tree: Vec<Value> = src
        .get("tree_states")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(id_kept)
        .map(|mut t| {
            let children: Vec<Value> = t
                .get("children")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(id_kept)
                .collect();
            t["children"] = Value::Array(children);
            t
        })
        .collect();

    let connections: Vec<Value> = src
        .get("connections")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| {
            let from = c.get("from").and_then(|v| v.as_str());
            let to = c.get("to").and_then(|v| v.as_str());
            matches!((from, to), (Some(f), Some(t)) if keep_ids.contains(f) && keep_ids.contains(t))
        })
        .collect();

    let features = compute_features(&frames);
    let data = json!({
        "metadata": { "created_by": "web" },
        "frames": frames,
        "connections": connections,
        "group_states": src.get("group_states").cloned().unwrap_or_else(|| json!([])),
        "fold_states": src.get("fold_states").cloned().unwrap_or_else(|| json!([])),
        "tree_states": tree,
        "favorite_items": src
            .get("favorite_items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|x| id_kept(x))
            .collect::<Vec<_>>(),
        "pinned_items": src
            .get("pinned_items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|x| id_kept(x))
            .collect::<Vec<_>>(),
    });

    // 実機の .lnfragment と同じく、entire_body と外側の両方に展開する
    let entire_body = json!({
        "format": "note",
        "version": FORMAT_VERSION,
        "features": features,
        "data": data,
    });

    let d = entire_body
        .pointer("/data")
        .cloned()
        .unwrap_or_else(|| json!({}));
    json!({
        "entire_body": entire_body,
        "frames": d.get("frames").cloned().unwrap_or_else(|| json!([])),
        "connections": d.get("connections").cloned().unwrap_or_else(|| json!([])),
        "group_states": d.get("group_states").cloned().unwrap_or_else(|| json!([])),
        "fold_states": d.get("fold_states").cloned().unwrap_or_else(|| json!([])),
        "tree_states": d.get("tree_states").cloned().unwrap_or_else(|| json!([])),
        "favorite_items": d.get("favorite_items").cloned().unwrap_or_else(|| json!([])),
        "pinned_items": d.get("pinned_items").cloned().unwrap_or_else(|| json!([])),
    })
}

/// `.lnfragment` を ZIP（body のみ）にする
pub fn build_fragment(body: &Value) -> Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("body", opts)?;
        w.write_all(serde_json::to_string(body)?.as_bytes())?;
        w.finish()?;
    }
    Ok(buf.into_inner())
}

/// 提出前の構造チェック。問題点を文字列で返す（空なら OK）。
pub fn check_note(body: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let frames = body
        .pointer("/data/frames")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if frames.is_empty() {
        issues.push(i18n::pick("カードが 1 枚もありません", "No cards").into());
    }

    let features: Vec<&str> = body
        .get("features")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    if !features.contains(&"sheet") {
        issues.push(
            i18n::pick(
                "features に \"sheet\" がありません",
                "features is missing \"sheet\"",
            )
            .into(),
        );
    }
    if !features.contains(&"hangingPunctuation") {
        issues.push(
            i18n::pick(
                "features に \"hangingPunctuation\" がありません",
                "features is missing \"hangingPunctuation\"",
            )
            .into(),
        );
    }

    let mut ids: HashSet<&str> = HashSet::new();
    for (i, f) in frames.iter().enumerate() {
        match f.get("id").and_then(|v| v.as_str()) {
            Some(id) => {
                if !ids.insert(id) {
                    issues.push(if i18n::is_en() {
                        format!("Card {} has a duplicate id: {id}", i + 1)
                    } else {
                        format!("カード {} の id が重複しています: {id}", i + 1)
                    });
                }
            }
            None => issues.push(if i18n::is_en() {
                format!("Card {} has no id", i + 1)
            } else {
                format!("カード {} に id がありません", i + 1)
            }),
        }
    }

    let mut tree_ids: HashSet<&str> = HashSet::new();
    if let Some(arr) = body.pointer("/data/tree_states").and_then(|v| v.as_array()) {
        for t in arr {
            collect_tree_ids(t, &mut tree_ids);
        }
    }
    for id in &ids {
        if !tree_ids.contains(id) {
            issues.push(if i18n::is_en() {
                format!("Card {id} is missing from tree_states")
            } else {
                format!("tree_states にカード {id} がありません")
            });
        }
    }

    if let Some(conns) = body.pointer("/data/connections").and_then(|v| v.as_array()) {
        for c in conns {
            for key in ["from", "to"] {
                if let Some(id) = c.get(key).and_then(|v| v.as_str()) {
                    if !ids.contains(id) {
                        issues.push(if i18n::is_en() {
                            format!("connections.{key} points to a missing card: {id}")
                        } else {
                            format!("connections の {key} が存在しないカードを指しています: {id}")
                        });
                    }
                }
            }
        }
    }

    issues
}

fn collect_tree_ids<'a>(node: &'a Value, out: &mut HashSet<&'a str>) {
    if let Some(id) = node.get("id").and_then(|v| v.as_str()) {
        out.insert(id);
    }
    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        for c in children {
            match c.as_str() {
                Some(id) => {
                    out.insert(id);
                }
                None => collect_tree_ids(c, out),
            }
        }
    }
}

// ---------------- UUID / 乱数（外部クレートなし） ----------------
fn urandom(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    } else {
        // 最後の手段（時刻ベース）
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, b) in buf.iter_mut().enumerate() {
            *b = ((t >> (i % 16 * 8)) & 0xff) as u8;
        }
    }
    buf
}

fn rand_u32() -> u32 {
    let b = urandom(4);
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// RFC 4122 v4
pub fn uuid() -> String {
    let mut b = urandom(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}{}{}{}-{}{}-{}{}-{}{}-{}{}{}{}{}{}",
        h[0],
        h[1],
        h[2],
        h[3],
        h[4],
        h[5],
        h[6],
        h[7],
        h[8],
        h[9],
        h[10],
        h[11],
        h[12],
        h[13],
        h[14],
        h[15]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_body() -> Value {
        json!({
            "format": "note", "version": FORMAT_VERSION,
            "data": { "frames": [
                { "id": "a", "type": "title", "metadata": { "author": { "name": "三浦" } },
                  "gadgets": { "title": { "text": "こんにちは" }, "sheet": {} } },
                { "id": "b", "type": "pdf", "gadgets": { "title": { "text": "   " } } }
            ]}
        })
    }

    #[test]
    fn round_trips_note() {
        let body = sample_body();
        let header = make_header(Some("u1"), Some("dev"));
        let zip = build_note("3", &header, &body).unwrap();
        let note = parse_note(&zip).unwrap();
        assert_eq!(note.version, "3");
        assert_eq!(note.header.unwrap()["format"], "note");
        let cards = cards_of(&note.body);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].texts, vec!["こんにちは"]);
        assert_eq!(cards[0].author.as_deref(), Some("三浦"));
        assert!(cards[1].texts.is_empty());
    }

    #[test]
    fn builds_card_tree() {
        let mut body = make_empty_body();
        body["data"]["frames"] = json!([make_card("あ", "title", None, 0)]);
        rebuild_tree_states(&mut body);
        assert_eq!(
            body["data"]["tree_states"][0]["id"],
            body["data"]["frames"][0]["id"]
        );
        assert_eq!(body["features"], json!(["sheet", "hangingPunctuation"]));
    }

    #[test]
    fn uuid_shape() {
        let u = uuid();
        assert_eq!(u.len(), 36);
        assert_eq!(u.chars().filter(|c| *c == '-').count(), 4);
        assert_eq!(&u[14..15], "4");
    }

    #[test]
    fn rejects_non_zip() {
        assert!(parse_note(b"<html>nope</html>")
            .unwrap_err()
            .to_string()
            .contains("ZIP ではありません"));
    }

    fn fragment_source() -> Value {
        json!({
            "format": "note", "version": FORMAT_VERSION,
            "data": {
                "frames": [
                    { "id": "a", "type": "title", "gadgets": { "title": { "text": "A" } } },
                    { "id": "b", "type": "pdf", "gadgets": { "sheet": {}, "quiz": {} } }
                ],
                "connections": [ { "from": "a", "to": "b" }, { "from": "b", "to": "a" } ],
                "tree_states": [ { "id": "a", "children": [ { "id": "b", "children": [] } ] } ],
                "favorite_items": [], "pinned_items": []
            }
        })
    }

    #[test]
    fn fragment_keeps_selected_cards_and_refs() {
        let frag = build_fragment_body(&fragment_source(), Some(&[0]));
        assert!(frag.get("entire_body").is_some());
        let frames = frag["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["id"], "a");
        // b を指す接続は落ちる
        assert_eq!(frag["connections"].as_array().unwrap().len(), 0);
        // tree は a だけ残り、子 b は落ちる
        assert_eq!(frag["tree_states"].as_array().unwrap().len(), 1);
        assert!(frag["tree_states"][0]["children"]
            .as_array()
            .unwrap()
            .is_empty());
        // quiz を含む b は残っていないので features は sheet のみ
        assert_eq!(frag["entire_body"]["features"], json!(["sheet"]));
    }

    #[test]
    fn reads_card_content_and_assets() {
        let body = json!({ "data": { "frames": [
            { "id": "a", "type": "pdf", "gadgets": {},
              "content": { "asset": { "remote_id": "r1", "extension": ".pdf", "description": "資料" },
                           "page_index": 2 } },
            { "id": "b", "type": "quiz", "gadgets": {},
              "content": { "title": "小テスト", "question_count": 3, "preset": "survey" } }
        ]}});
        let cards = cards_of(&body);
        assert_eq!(cards[0].asset.as_ref().unwrap().remote_id, "r1");
        assert_eq!(cards[0].detail.as_deref(), Some("資料・.pdf・3ページ目"));
        assert_eq!(cards[1].detail.as_deref(), Some("小テスト・3問・survey"));
    }

    #[test]
    fn check_accepts_nested_tree_and_reports_missing_features() {
        let mut body = fragment_source();
        body["data"]["tree_states"] = json!([
            { "id": "a", "children": [ { "id": "b", "children": [] } ] }
        ]);
        body["data"]["connections"] = json!([]);
        body["features"] = json!(["sheet", "hangingPunctuation"]);
        assert!(check_note(&body).is_empty(), "{:?}", check_note(&body));

        body["features"] = json!([]);
        let issues = check_note(&body);
        assert!(issues.iter().any(|i| i.contains("hangingPunctuation")));
    }
}
