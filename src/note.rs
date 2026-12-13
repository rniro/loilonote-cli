//! `.lnnote`（ZIP）の解析・生成と、カード（frame）の組み立て

use std::io::{Read, Write};

use anyhow::{anyhow, Context, Result};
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
        return Err(anyhow!("ZIP ではありません: {}", head.trim()));
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("ZIP を開けません")?;

    let body_raw =
        read_entry(&mut zip, "body")?.ok_or_else(|| anyhow!("ZIP 内に body がありません"))?;
    let header_raw = read_entry(&mut zip, "header")?;
    let version_raw = read_entry(&mut zip, "version")?;

    let body: Value = serde_json::from_str(&body_raw).context("body が JSON ではありません")?;
    let header = match header_raw {
        Some(h) => Some(serde_json::from_str(&h).context("header が JSON ではありません")?),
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
    f.read_to_string(&mut s)
        .with_context(|| format!("{name} を読めません"))?;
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
                    if !["title", "text", "rich_text", "text_box", "drawn"].contains(&key.as_str())
                    {
                        other_gadgets.push(key.clone());
                    }
                }
            }
            Card {
                index,
                id: f.get("id").and_then(|i| i.as_str()).map(str::to_string),
                kind: f
                    .get("type")
                    .and_then(|t| t.as_str())
                    .unwrap_or("?")
                    .to_string(),
                author: f
                    .get("metadata")
                    .and_then(|m| m.get("author"))
                    .and_then(|a| a.get("name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_string),
                texts,
                other_gadgets,
            }
        })
        .collect()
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
}
