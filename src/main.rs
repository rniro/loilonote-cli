//! loilonote — ロイロノート 非公式 CLI
//!
//! 読み取り:
//!   loilonote courses [--json]                授業一覧
//!   loilonote notes <courseId> [--json]       ノート一覧
//!   loilonote read <noteId> [--json]          カード本文
//!   loilonote search <keyword>                ノート名を検索
//!   loilonote whoami [--json]                 自分の情報
//!
//! 書き込み:
//!   loilonote new <courseId> <name> [text...]        新規ノート
//!   loilonote append <noteId> <courseId> <text...>   カードを追加
//!   loilonote set <noteId> <courseId> <index> <text...>  カードを書き換え
//!   loilonote rename <noteId> <newName...>           名前変更
//!   loilonote delete <noteId>                        削除（危険）
//!
//! 認証:
//!   loilonote login      ブラウザでログイン
//!   loilonote status     ログイン状態
//!   loilonote refresh    トークン取り直し
//!   loilonote logout     ログイン情報を削除
//!
//! 書き込み時は `~/.loilonote/backups/` に元データを保存します。

mod api;
mod auth;
mod browser;
mod config;
mod note;
mod timeutil;
mod token;

use anyhow::{anyhow, Result};
use serde_json::json;

use api::{Api, Me};
use config::Paths;
use note::cards_of;

fn main() {
    if let Err(e) = run() {
        eprintln!("エラー: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");

    let cmd = args.first().cloned().unwrap_or_default();
    let rest = if args.is_empty() {
        &args[..]
    } else {
        &args[1..]
    };

    if cmd.is_empty() || cmd == "-h" || cmd == "--help" || cmd == "help" {
        print_help();
        return Ok(());
    }

    let paths = Paths::locate()?;

    match cmd.as_str() {
        "login" => {
            auth::login(&paths)?;
        }
        "logout" => {
            let _ = std::fs::remove_dir_all(paths.profile());
            token::clear(&paths);
            let _ = std::fs::remove_file(paths.home.join("cookies.json"));
            println!("ログイン情報を削除しました。");
        }
        "status" => {
            if !auth::status(&paths)? {
                std::process::exit(1);
            }
        }
        "refresh" => {
            let tk = auth::refresh(&paths)?;
            println!("トークンを更新しました: {}…", &tk[..tk.len().min(6)]);
        }

        // ---------------- 読み取り ----------------
        "courses" => {
            let api = Api::new(token::get(&paths, false)?)?;
            let list = api.list_courses()?;
            if as_json {
                let arr: Vec<_> = list
                    .iter()
                    .map(|c| json!({ "id": c.id, "name": c.name, "group": c.group }))
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr)?);
                return Ok(());
            }
            let mut last: Option<&str> = None;
            for c in &list {
                if c.group.as_deref() != last {
                    last = c.group.as_deref();
                    if let Some(g) = &c.group {
                        println!("[{g}]");
                    }
                }
                println!("{}\t{}", c.id, c.name);
            }
        }

        "notes" => {
            need(rest, 1, "loilonote notes <courseId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let list = api.list_notes(&rest[0])?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            for n in &list {
                println!("{}", api::json_note_summary(n));
            }
        }

        "read" => {
            need(rest, 1, "loilonote read <noteId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&api::note_json(&note, &rest[0]))?
                );
                return Ok(());
            }
            print_cards(&note.body, &rest[0], &note.version);
        }

        // ノートの中身をそのまま調べる
        "body" => {
            need(rest, 1, "loilonote body <noteId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            println!("{}", serde_json::to_string_pretty(&note.body)?);
        }

        "dump" => {
            need(rest, 1, "loilonote dump <noteId> [--out file.lnnote]")?;
            let mut out = format!("{}.lnnote", rest[0]);
            let mut i = 1;
            while i < rest.len() {
                if rest[i] == "--out" && i + 1 < rest.len() {
                    out = rest[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let api = Api::new(token::get(&paths, false)?)?;
            let raw = api.download_note_raw(&rest[0])?;
            std::fs::write(&out, &raw)?;
            println!("保存しました: {out}（{} バイト）", raw.len());
        }

        "inspect" => {
            need(rest, 1, "loilonote inspect <noteId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let raw = api.download_note_raw(&rest[0])?;
            let parsed = note::parse_note(&raw)?;
            inspect_note(&rest[0], raw.len(), &parsed);
        }

        "find" => {
            need(rest, 2, "loilonote find <noteId> <keyword>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let kw = rest[1..].join(" ").to_lowercase();
            let cards = cards_of(&note.body);
            let mut hit = 0;
            for c in &cards {
                for t in &c.texts {
                    if t.to_lowercase().contains(&kw) {
                        println!("カード {} [{}]", c.index + 1, c.kind);
                        for line in t.split('\n') {
                            println!("  {line}");
                        }
                        hit += 1;
                        break;
                    }
                }
            }
            if hit == 0 {
                println!("カード本文に該当なし");
            }
        }

        "open" => {
            need(rest, 1, "loilonote open <file.lnnote>")?;
            let raw = std::fs::read(&rest[0])?;
            let parsed = note::parse_note(&raw)?;
            print_cards(&parsed.body, &rest[0], &parsed.version);
        }

        // 提出物・資料・タイムライン
        "unsubmitted" => {
            let api = Api::new(token::get(&paths, false)?)?;
            let now = timeutil::now_unix();
            let mut rows: Vec<(bool, i64, String, serde_json::Value)> = Vec::new();
            for c in api.list_courses()? {
                let Ok(list) = api.list_submissions(&c.id) else {
                    continue;
                };
                for s in list {
                    if s.get("submitted")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let expiry = s.get("expiry").and_then(|v| v.as_str()).unwrap_or("");
                    let ts = timeutil::parse_rfc3339(expiry);
                    let expired = ts.map(|t| t < now).unwrap_or(false);
                    rows.push((
                        expired,
                        ts.unwrap_or(if expired { 0 } else { i64::MAX }),
                        c.name.clone(),
                        s,
                    ));
                }
            }
            rows.sort_by(|a, b| {
                if a.0 != b.0 {
                    a.0.cmp(&b.0) // 期限内 → 期限切れ
                } else if a.0 {
                    b.1.cmp(&a.1) // 期限切れは新しい順
                } else {
                    a.1.cmp(&b.1) // 期限内は締切が近い順
                }
            });

            if as_json {
                let arr: Vec<_> = rows
                    .iter()
                    .map(|(expired, _, course, s)| {
                        json!({
                            "courseName": course,
                            "number": s.get("submission_number"),
                            "message": s.get("message"),
                            "expiry": s.get("expiry"),
                            "expired": expired,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr)?);
                return Ok(());
            }
            if rows.is_empty() {
                println!("未提出はありません");
            }
            for (expired, _, course, s) in &rows {
                println!(
                    "[{}] {}\t#{}\t{}\t{}",
                    if *expired {
                        "期限切れ"
                    } else {
                        "期限内"
                    },
                    course,
                    s.get("submission_number")
                        .map(value_text)
                        .unwrap_or_default(),
                    s.get("expiry").and_then(|v| v.as_str()).unwrap_or("-"),
                    s.get("message").and_then(|v| v.as_str()).unwrap_or("")
                );
            }
        }

        "assignments" => {
            need(rest, 1, "loilonote assignments <courseId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let list = api.list_submissions(&rest[0])?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            for s in &list {
                let submitted = s
                    .get("submitted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                println!(
                    "[{}] #{}\t{}\t{}",
                    if submitted { "提出済" } else { "未提出" },
                    s.get("submission_number")
                        .map(value_text)
                        .unwrap_or_default(),
                    s.get("expiry").and_then(|v| v.as_str()).unwrap_or("-"),
                    s.get("message").and_then(|v| v.as_str()).unwrap_or("")
                );
            }
        }

        "materials" => {
            need(rest, 1, "loilonote materials <courseId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let tree = api.materials_tree(&rest[0])?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&tree_json(&tree))?);
                return Ok(());
            }
            if tree.is_empty() {
                println!("資料箱は空です");
            }
            for node in &tree {
                print_material(node, 0);
            }
        }

        "timeline" => {
            need(rest, 1, "loilonote timeline <courseId> [count]")?;
            let count: u32 = rest.get(1).and_then(|v| v.parse().ok()).unwrap_or(100);
            let api = Api::new(token::get(&paths, false)?)?;
            let list = api.timeline(&rest[0], count)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            for e in &list {
                let kind = e.get("type").and_then(|v| v.as_str()).unwrap_or("?");
                let p = e.get(kind).unwrap_or(&serde_json::Value::Null);
                let author = p
                    .get("author")
                    .and_then(|a| a.get("display_name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let message = p
                    .get("message")
                    .or_else(|| p.get("submission_message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let number = p
                    .get("submission_number")
                    .map(value_text)
                    .unwrap_or_default();
                let doc = p
                    .get("document")
                    .and_then(|d| d.get("id"))
                    .map(value_text)
                    .unwrap_or_default();
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}",
                    e.get("timestamp").and_then(|v| v.as_str()).unwrap_or("-"),
                    kind,
                    author,
                    if number.is_empty() {
                        String::new()
                    } else {
                        format!("#{number}")
                    },
                    if doc.is_empty() {
                        String::new()
                    } else {
                        format!("doc:{doc}")
                    },
                    truncate(message, 60)
                );
            }
        }

        "doc" => {
            need(rest, 1, "loilonote doc <documentId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let raw = api.download_document(&rest[0])?;
            let parsed = note::parse_note(&raw)?;
            let body = parsed
                .body
                .get("entire_body")
                .cloned()
                .unwrap_or(parsed.body);
            if as_json {
                let note = note::Note {
                    version: parsed.version.clone(),
                    header: parsed.header.clone(),
                    body: body.clone(),
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&api::note_json(&note, &rest[0]))?
                );
                return Ok(());
            }
            print_cards(&body, &rest[0], &parsed.version);
        }

        "search" => {
            need(rest, 1, "loilonote search <keyword>")?;
            let kw = &rest[0];
            let api = Api::new(token::get(&paths, false)?)?;
            let mut hit = 0;
            for c in api.list_courses()? {
                let Ok(list) = api.list_notes(&c.id) else {
                    continue;
                };
                for n in &list {
                    let name = n.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                    if name.contains(kw.as_str()) {
                        println!(
                            "{}\t{}\t{}\t{}",
                            c.name,
                            n.get("id").and_then(|v| v.as_str()).unwrap_or("-"),
                            n.get("updated_at").and_then(|v| v.as_str()).unwrap_or("-"),
                            name
                        );
                        hit += 1;
                    }
                }
            }
            if hit == 0 {
                println!("ノート名に該当なし");
            }
        }

        "whoami" => {
            let api = Api::new(token::get(&paths, false)?)?;
            let me = whoami(&paths, &api)?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "id": me.id_str(), "name": me.name, "username": me.username
                    }))?
                );
                return Ok(());
            }
            println!(
                "{}\t{}\t{}",
                me.id_str().unwrap_or_else(|| "-".into()),
                me.name.unwrap_or_else(|| "-".into()),
                me.username.unwrap_or_else(|| "-".into())
            );
        }

        // ---------------- 書き込み ----------------
        "new" => {
            need(rest, 2, "loilonote new <courseId> <name> [text...]")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let me = whoami(&paths, &api)?;
            let course_id = &rest[0];
            let name = &rest[1];
            let texts: Vec<String> = rest[2..].to_vec();
            let res = api.create_note(course_id, name, &texts, Some(&me))?;
            let id = res
                .get("id")
                .and_then(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| Some(v.to_string()))
                })
                .unwrap_or_else(|| "?".into());
            println!("作成しました: id={} name={}", id, name);
            println!("  読む: loilonote read {}", id);
        }

        "append" => {
            need(rest, 3, "loilonote append <noteId> <courseId> <text...>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let me = whoami(&paths, &api)?;
            let note_id = &rest[0];
            let course_id = &rest[1];
            let text = rest[2..].join(" ");
            let author = me.id_str().zip(me.name.clone());
            let author_ref = author.as_ref().map(|(id, n)| (id.as_str(), n.as_str()));
            let backup = api.update_note(note_id, course_id, &paths, |body| {
                let data = body
                    .get_mut("data")
                    .and_then(|d| d.as_object_mut())
                    .ok_or_else(|| anyhow!("body.data がありません"))?;
                let frames = data
                    .entry("frames")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .ok_or_else(|| anyhow!("frames が配列ではありません"))?;
                let index = frames.len();
                frames.push(note::make_card(&text, "title", author_ref, index));
                Ok(())
            })?;
            println!("カードを追加しました: \"{text}\"");
            println!("  バックアップ: {backup}");
        }

        "set" => {
            need(
                rest,
                4,
                "loilonote set <noteId> <courseId> <index> <text...>",
            )?;
            let index: usize = rest[2]
                .parse()
                .map_err(|_| anyhow!("index は 0 以上の整数: {}", rest[2]))?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note_id = &rest[0];
            let course_id = &rest[1];
            let text = rest[3..].join(" ");
            let backup = api.update_note(note_id, course_id, &paths, |body| {
                let frames = body
                    .get_mut("data")
                    .and_then(|d| d.get_mut("frames"))
                    .and_then(|f| f.as_array_mut())
                    .ok_or_else(|| anyhow!("frames がありません"))?;
                let total = frames.len();
                let f = frames
                    .get_mut(index)
                    .ok_or_else(|| anyhow!("カード {index} がありません（全 {total} 枚）"))?;
                let gadgets = f
                    .as_object_mut()
                    .ok_or_else(|| anyhow!("カードがオブジェクトではありません"))?
                    .entry("gadgets")
                    .or_insert_with(|| json!({}));
                let g = gadgets
                    .as_object_mut()
                    .ok_or_else(|| anyhow!("gadgets がオブジェクトではありません"))?;
                let title = g
                    .entry("title")
                    .or_insert_with(|| json!({ "attributes": [] }));
                title
                    .as_object_mut()
                    .ok_or_else(|| anyhow!("title がオブジェクトではありません"))?
                    .insert("text".into(), json!(text));
                Ok(())
            })?;
            println!("カード {index} を書き換えました: \"{text}\"");
            println!("  バックアップ: {backup}");
        }

        "rename" => {
            need(rest, 2, "loilonote rename <noteId> <newName...>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let name = rest[1..].join(" ");
            api.rename(&rest[0], &name)?;
            println!("名前を変更しました: {name}");
        }

        "delete" => {
            need(rest, 1, "loilonote delete <noteId>")?;
            let api = Api::new(token::get(&paths, false)?)?;
            api.delete(&rest[0])?;
            println!("削除しました: {}", rest[0]);
        }

        other => {
            return Err(anyhow!("不明なコマンド: {other}（--help を参照）"));
        }
    }

    Ok(())
}

fn print_cards(body: &serde_json::Value, label: &str, version: &str) {
    let cards = cards_of(body);
    println!(
        "ノート {}（format {}）— {} カード",
        label,
        version,
        cards.len()
    );
    for c in &cards {
        println!(
            "\n──── カード {}/{} [{}]{}",
            c.index + 1,
            cards.len(),
            c.kind,
            c.author
                .as_ref()
                .map(|a| format!(" by {a}"))
                .unwrap_or_default()
        );
        if c.texts.is_empty() {
            println!(
                "  (テキストなし){}",
                if c.other_gadgets.is_empty() {
                    String::new()
                } else {
                    format!(" gadget: {}", c.other_gadgets.join(", "))
                }
            );
        }
        for t in &c.texts {
            for line in t.split('\n') {
                println!("  {line}");
            }
        }
    }
}

fn inspect_note(id: &str, bytes: usize, note: &note::Note) {
    let body = &note.body;
    let frames = body
        .pointer("/data/frames")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let connections = body
        .pointer("/data/connections")
        .and_then(|v| v.as_array())
        .map(|v| v.len())
        .unwrap_or(0);
    let tree = body.pointer("/data/tree_states").and_then(|v| v.as_array());
    let features = body
        .get("features")
        .and_then(|v| v.as_array())
        .map(|v| {
            v.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();

    let mut types: std::collections::BTreeMap<&str, usize> = Default::default();
    let mut gadgets: std::collections::BTreeMap<&str, usize> = Default::default();
    for f in &frames {
        if let Some(t) = f.get("type").and_then(|v| v.as_str()) {
            *types.entry(t).or_default() += 1;
        }
        if let Some(g) = f.get("gadgets").and_then(|v| v.as_object()) {
            for k in g.keys() {
                *gadgets.entry(k.as_str()).or_default() += 1;
            }
        }
    }

    println!("ノート {id}（{} バイト）", bytes);
    println!("version: {}", note.version);
    println!(
        "header : {}",
        note.header
            .as_ref()
            .map(|h| {
                h.as_object()
                    .map(|o| o.keys().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_else(|| "-".into())
            })
            .unwrap_or_else(|| "(なし)".into())
    );
    println!(
        "body   : format={} version={}",
        body.get("format").and_then(|v| v.as_str()).unwrap_or("-"),
        body.get("version").and_then(|v| v.as_str()).unwrap_or("-")
    );
    println!("features: [{features}]");
    println!("frames : {} 枚", frames.len());
    if !types.is_empty() {
        println!(
            "types  : {}",
            types
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !gadgets.is_empty() {
        println!(
            "gadgets: {}",
            gadgets
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    println!("tree   : {}", tree.map(|v| v.len()).unwrap_or(0));
    println!("connect: {connections}");
    if let Some(tree) = tree {
        for root in tree {
            print_tree(root, 0);
        }
    }
}

fn print_tree(node: &serde_json::Value, depth: usize) {
    let id = node.get("id").and_then(|v| v.as_str()).unwrap_or("-");
    println!("{}{}", "  ".repeat(depth), id);
    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        for c in children {
            print_tree(c, depth + 1);
        }
    }
}

fn print_material(node: &api::MaterialNode, depth: usize) {
    let indent = "  ".repeat(depth);
    println!(
        "{}- {} ({})",
        indent,
        node.name.as_deref().unwrap_or("(無名)"),
        node.id
    );
    for d in &node.documents {
        println!(
            "{}  - {} [{}] {}",
            indent,
            d.get("name").and_then(|v| v.as_str()).unwrap_or("(無名)"),
            d.get("extension").and_then(|v| v.as_str()).unwrap_or("?"),
            d.get("id").map(value_text).unwrap_or_default()
        );
    }
    for c in &node.children {
        print_material(c, depth + 1);
    }
}

fn tree_json(nodes: &[api::MaterialNode]) -> serde_json::Value {
    serde_json::Value::Array(
        nodes
            .iter()
            .map(|n| {
                json!({
                    "id": n.id,
                    "name": n.name,
                    "documents": n.documents,
                    "children": tree_json(&n.children),
                })
            })
            .collect(),
    )
}

fn value_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out.replace('\n', " ")
}

fn whoami(paths: &Paths, api: &Api) -> Result<Me> {
    let cookies = auth::cookies_for_api(paths)?;
    api.whoami(&cookies)?.ok_or_else(|| {
        anyhow!("自分の情報が取得できません（`loilonote login` でログインし直してください）")
    })
}

fn need(args: &[String], n: usize, usage: &str) -> Result<()> {
    if args.len() < n {
        return Err(anyhow!("引数が足りません。\n  {usage}"));
    }
    Ok(())
}

fn print_help() {
    println!(
        "loilonote — ロイロノート 非公式 CLI

読み取り:
  loilonote courses [--json]                 授業一覧
  loilonote notes <courseId> [--json]        ノート一覧
  loilonote read <noteId> [--json]           カード本文
  loilonote search <keyword>                 ノート名を検索
  loilonote whoami [--json]                  自分の情報

提出物・資料・タイムライン:
  loilonote unsubmitted [--json]             全授業の未提出
  loilonote assignments <courseId> [--json]  提出物の一覧
  loilonote materials <courseId> [--json]    資料箱（再帰）
  loilonote timeline <courseId> [count]      タイムライン
  loilonote doc <documentId> [--json]        資料を読む（.lnfragment）

ノートの構造を調べる:
  loilonote body <noteId>                    ノートの body を JSON で表示
  loilonote inspect <noteId>                 構造の要約（型・gadget・tree）
  loilonote dump <noteId> [--out file]       .lnnote を保存
  loilonote open <file>                      ローカルの .lnnote / .lnfragment を表示
  loilonote find <noteId> <keyword>          カード本文を検索

書き込み:
  loilonote new <courseId> <name> [text...]           新規ノート
  loilonote append <noteId> <courseId> <text...>      カードを追加
  loilonote set <noteId> <courseId> <index> <text...> カードを書き換え
  loilonote rename <noteId> <newName...>              名前変更
  loilonote delete <noteId>                           削除（危険）

認証:
  loilonote login      ブラウザでログイン
  loilonote status     ログイン状態
  loilonote refresh    トークン取り直し
  loilonote logout     ログイン情報を削除

環境変数:
  LOILONOTE_HOME     保存先（既定 ~/.loilonote）
  LOILONOTE_BROWSER  Chromium の実行ファイル
  LOILONOTE_PROFILE  ブラウザプロファイル

書き込み時は ~/.loilonote/backups/ に元データを保存します。"
    );
}
