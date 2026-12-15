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
mod diff;
mod i18n;
mod note;
mod png;
mod safety;
mod timeutil;
mod token;

use anyhow::{anyhow, Result};
use serde_json::json;

use api::{Api, Me};
use config::Paths;
use note::cards_of;

fn main() {
    // `loilonote ... | head` で Broken pipe パニックにしない
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    if let Err(e) = run() {
        if i18n::is_en() {
            eprintln!("Error: {e}");
        } else {
            eprintln!("エラー: {e}");
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    i18n::init(&mut args);
    safety::init(&mut args);
    let as_json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    let redact = args.iter().any(|a| a == "--redact");
    args.retain(|a| a != "--redact");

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
            say!("ログイン情報を削除しました。", "Login data removed.");
        }
        "status" => {
            if !auth::status(&paths)? {
                std::process::exit(1);
            }
        }
        "refresh" => {
            let (tk, method) = auth::refresh_with_method(&paths)?;
            match method {
                auth::RefreshMethod::Session => say!(
                    "✓ セッションCookieから更新しました（{}…・ブラウザ不要）",
                    "✓ Refreshed from the session cookie ({}..., no browser)",
                    &tk[..tk.len().min(6)]
                ),
                auth::RefreshMethod::Browser => say!(
                    "✓ ブラウザで再ログインして更新しました（{}…）",
                    "✓ Refreshed after signing in with the browser ({}...)",
                    &tk[..tk.len().min(6)]
                ),
            }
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
            need(rest, 1, "loilonote notes <courseId> [--days N] [--limit N]")?;
            let (days, limit) = parse_days_limit(&rest[1..])?;
            let api = Api::new(token::get(&paths, false)?)?;
            let list = recent_notes(api.list_notes(&rest[0])?, days, limit);
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            for n in &list {
                println!("{}", api::json_note_summary(n));
            }
        }

        // 全授業から直近のノートを集める
        "recent" => {
            let mut days = 7u32;
            let mut limit = 30usize;
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--days" && i + 1 < rest.len() {
                    days = parse_num(&rest[i + 1], "--days")?;
                    i += 2;
                } else if let Some(v) = rest[i].strip_prefix("--days=") {
                    days = parse_num(v, "--days")?;
                    i += 1;
                } else if rest[i] == "--limit" && i + 1 < rest.len() {
                    limit = parse_num(&rest[i + 1], "--limit")?;
                    i += 2;
                } else if let Some(v) = rest[i].strip_prefix("--limit=") {
                    limit = parse_num(v, "--limit")?;
                    i += 1;
                } else if let Ok(d) = rest[i].parse::<u32>() {
                    days = d;
                    i += 1;
                } else {
                    fail!(
                        "不明な引数: {}（日数 / --days / --limit）",
                        "Unknown argument: {} (days / --days / --limit)",
                        rest[i]
                    );
                }
            }

            let api = Api::new(token::get(&paths, false)?)?;
            let cutoff = timeutil::now_unix() - days as i64 * 86_400;
            let mut rows: Vec<(i64, String, String, String, String)> = Vec::new();
            for c in api.list_courses()? {
                polite_pause();
                let Ok(list) = api.list_notes(&c.id) else {
                    continue;
                };
                for n in list {
                    let Some(ts) = note_timestamp(&n) else {
                        continue;
                    };
                    if ts < cutoff {
                        continue;
                    }
                    rows.push((
                        ts,
                        n.get("updated_at")
                            .or_else(|| n.get("metadata_updated_at"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        c.name.clone(),
                        n.get("id").map(value_text).unwrap_or_default(),
                        n.get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    ));
                }
            }
            rows.sort_by_key(|r| std::cmp::Reverse(r.0));
            rows.truncate(limit);

            if as_json {
                let arr: Vec<_> = rows
                    .iter()
                    .map(|(_, updated_at, course, id, name)| {
                        json!({
                            "updatedAt": updated_at,
                            "course": course,
                            "noteId": id,
                            "name": name,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr)?);
                return Ok(());
            }
            if rows.is_empty() {
                say!(
                    "直近 {days} 日で更新されたノートはありません",
                    "No notes updated in the last {days} days"
                );
                return Ok(());
            }
            for (_, updated_at, course, id, name) in &rows {
                println!("{updated_at}\t{course}\t{id}\t{name}");
            }
        }

        "read" => {
            need(rest, 1, "loilonote read <noteId> [--limit N] [--range A-B]")?;
            let range = parse_card_range(&rest[1..])?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&api::note_json(&note, &rest[0]))?
                );
                return Ok(());
            }
            print_cards(&note.body, &rest[0], &note.version, range);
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
            say!(
                "保存しました: {out}（{} バイト）",
                "Saved: {out} ({} bytes)",
                raw.len()
            );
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
                        say!("カード {} [{}]", "Card {} [{}]", c.index + 1, c.kind);
                        for line in t.split('\n') {
                            println!("  {line}");
                        }
                        hit += 1;
                        break;
                    }
                }
            }
            if hit == 0 {
                say!("カード本文に該当なし", "No matching card text");
            }
        }

        "assets" => {
            need(rest, 1, "loilonote assets <noteId> [--json]")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let body = unwrap_body(note.body);
            let cards = cards_of(&body);
            let rows: Vec<serde_json::Value> = cards
                .iter()
                .filter_map(|c| {
                    c.asset.as_ref().map(|a| {
                        json!({
                            "index": c.index,
                            "type": c.kind,
                            "id": c.id,
                            "extension": a.extension,
                            "description": a.description,
                            "remoteId": a.remote_id,
                        })
                    })
                })
                .collect();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
                return Ok(());
            }
            if rows.is_empty() {
                say!("ファイルを持つカードはありません", "No cards have files");
            }
            for r in &rows {
                println!(
                    "{}\t{}\t{}\t{}\t{}",
                    r["index"],
                    r["type"].as_str().unwrap_or("?"),
                    r["extension"].as_str().unwrap_or("-"),
                    truncate(r["description"].as_str().unwrap_or(""), 40),
                    r["remoteId"].as_str().unwrap_or("-")
                );
            }
        }

        "asset" => {
            need(
                rest,
                1,
                "loilonote asset <noteId> <index|--all> [--out f] [--out-dir d]",
            )?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let body = unwrap_body(note.body);
            let cards = cards_of(&body);

            if rest.get(1).map(|s| s == "--all").unwrap_or(false) {
                let mut dir = format!("{}_assets", rest[0]);
                let mut i = 2;
                while i < rest.len() {
                    if rest[i] == "--out-dir" && i + 1 < rest.len() {
                        dir = rest[i + 1].clone();
                        i += 2;
                    } else if let Some(v) = rest[i].strip_prefix("--out-dir=") {
                        dir = v.to_string();
                        i += 1;
                    } else {
                        fail!("不明な引数: {}", "Unknown argument: {}", rest[i]);
                    }
                }
                std::fs::create_dir_all(&dir)?;

                let mut seen: std::collections::BTreeMap<String, (Option<String>, Option<String>)> =
                    Default::default();
                for c in &cards {
                    if let Some(a) = &c.asset {
                        seen.entry(a.remote_id.clone())
                            .or_insert_with(|| (a.extension.clone(), a.description.clone()));
                    }
                }
                if seen.is_empty() {
                    say!("ファイルを持つカードはありません", "No cards have files");
                    return Ok(());
                }
                say!(
                    "{} 件を {dir} に保存します",
                    "Saving {} files to {dir}",
                    seen.len()
                );
                for (n, (remote_id, (ext, desc))) in seen.iter().enumerate() {
                    let ext = normalize_ext(ext.as_deref());
                    let base = safe_name(
                        desc.as_deref().unwrap_or(""),
                        &remote_id[..8.min(remote_id.len())],
                    );
                    let mut path = format!("{dir}/{base}{ext}");
                    let mut k = 2;
                    while std::path::Path::new(&path).exists() {
                        path = format!("{dir}/{base}-{k}{ext}");
                        k += 1;
                    }
                    let bytes = api.download_asset(remote_id)?;
                    std::fs::write(&path, &bytes)?;
                    say!(
                        "  {}/{} {path}（{} バイト）",
                        "  {}/{} {path} ({} bytes)",
                        n + 1,
                        seen.len(),
                        bytes.len()
                    );
                }
                return Ok(());
            }

            let index: usize = rest[1].parse().map_err(|_| {
                anyhow!(format!(
                    "{}{}",
                    i18n::pick("index は 0 以上の整数: ", "index must be an integer >= 0: "),
                    rest[1]
                ))
            })?;
            let mut out: Option<String> = None;
            let mut i = 2;
            while i < rest.len() {
                if rest[i] == "--out" && i + 1 < rest.len() {
                    out = Some(rest[i + 1].clone());
                    i += 2;
                } else if let Some(v) = rest[i].strip_prefix("--out=") {
                    out = Some(v.to_string());
                    i += 1;
                } else {
                    fail!("不明な引数: {}", "Unknown argument: {}", rest[i]);
                }
            }

            let card = cards.get(index).ok_or_else(|| {
                anyhow!(if i18n::is_en() {
                    format!("Card {index} does not exist ({} cards)", cards.len())
                } else {
                    format!("カード {index} がありません（全 {} 枚）", cards.len())
                })
            })?;
            let asset = card.asset.as_ref().ok_or_else(|| {
                anyhow!(if i18n::is_en() {
                    format!("Card {index} does not have a file")
                } else {
                    format!("カード {index} はファイルを持っていません")
                })
            })?;

            let ext = normalize_ext(asset.extension.as_deref());
            let path = out.unwrap_or_else(|| format!("{}{ext}", asset.remote_id));
            let bytes = api.download_asset(&asset.remote_id)?;
            std::fs::write(&path, &bytes)?;
            say!(
                "保存しました: {path}（{} バイト）{}",
                "Saved: {path} ({} bytes){}",
                bytes.len(),
                asset
                    .description
                    .as_ref()
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default()
            );
        }

        // ---------------- 読み取り専用の分析・出力 ----------------
        "outline" => {
            need(rest, 1, "loilonote outline <noteId> [--text]")?;
            let with_text = rest.iter().any(|a| a == "--text");
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let cards = cards_of(&unwrap_body(note.body));
            say!("index\ttype\tauthor\t内容", "index\ttype\tauthor\tsummary");
            for c in &cards {
                let mut d = c.detail.clone().unwrap_or_default();
                if d.is_empty() {
                    d = c.texts.first().map(|t| truncate(t, 50)).unwrap_or_default();
                } else if with_text && !c.texts.is_empty() {
                    d = format!("{d} / {}", truncate(&c.texts[0], 40));
                }
                println!(
                    "{}\t{}\t{}\t{}",
                    c.index,
                    c.kind,
                    c.author.as_deref().unwrap_or(""),
                    d
                );
            }
        }

        "stats" => {
            need(rest, 1, "loilonote stats <noteId> [--json]")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let body = unwrap_body(note.body);
            let cards = cards_of(&body);
            let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
            let mut authors: std::collections::BTreeMap<&str, usize> = Default::default();
            let mut exts: std::collections::BTreeMap<String, usize> = Default::default();
            let mut assets: std::collections::BTreeMap<String, String> = Default::default();
            let mut text_cards = 0;
            let mut chars = 0;
            for c in &cards {
                *kinds.entry(c.kind.as_str()).or_default() += 1;
                if let Some(a) = &c.author {
                    *authors.entry(a.as_str()).or_default() += 1;
                }
                if !c.texts.is_empty() {
                    text_cards += 1;
                }
                chars += c.texts.iter().map(|t| t.chars().count()).sum::<usize>();
                if let Some(a) = &c.asset {
                    assets.insert(a.remote_id.clone(), a.extension.clone().unwrap_or_default());
                    *exts
                        .entry(normalize_ext(a.extension.as_deref()))
                        .or_default() += 1;
                }
            }
            let features = body
                .get("features")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();

            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "noteId": rest[0],
                        "version": note.version,
                        "cards": cards.len(),
                        "types": kinds,
                        "authors": authors,
                        "textCards": text_cards,
                        "characters": chars,
                        "assets": assets.len(),
                        "assetExtensions": exts,
                        "features": features,
                    }))?
                );
                return Ok(());
            }
            say!(
                "ノート {}（version {}）",
                "Note {} (version {})",
                rest[0],
                note.version
            );
            say!("カード: {} 枚", "Cards: {}", cards.len());
            say!(
                "種類  : {}",
                "Types  : {}",
                kinds
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            say!(
                "作者  : {}",
                "Authors: {}",
                authors
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            say!(
                "テキスト: {text_cards} 枚 / {chars} 文字",
                "Text   : {text_cards} cards / {chars} chars"
            );
            say!(
                "ファイル: {} 件（{}）",
                "Files  : {} ({})",
                assets.len(),
                exts.iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if !features.is_empty() {
                println!("features: {features}");
            }
        }

        "export" => {
            need(rest, 1, "loilonote export <noteId> [--out file.md]")?;
            let mut out = format!("{}.md", rest[0]);
            let mut i = 1;
            while i < rest.len() {
                if rest[i] == "--out" && i + 1 < rest.len() {
                    out = rest[i + 1].clone();
                    i += 2;
                } else if let Some(v) = rest[i].strip_prefix("--out=") {
                    out = v.to_string();
                    i += 1;
                } else {
                    fail!("不明な引数: {}", "Unknown argument: {}", rest[i]);
                }
            }
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let cards = cards_of(&unwrap_body(note.body));

            let mut md = String::new();
            if i18n::is_en() {
                md.push_str(&format!("# Note {}\n\n", rest[0]));
            } else {
                md.push_str(&format!("# ノート {}\n\n", rest[0]));
            }
            for c in &cards {
                if !md.ends_with("\n\n") {
                    md.push('\n');
                }
                if i18n::is_en() {
                    md.push_str(&format!("## Card {} [{}]\n\n", c.index + 1, c.kind));
                } else {
                    md.push_str(&format!("## カード {} [{}]\n\n", c.index + 1, c.kind));
                }
                if let Some(a) = &c.author {
                    let a = if redact { redact_name(a) } else { a.clone() };
                    if i18n::is_en() {
                        md.push_str(&format!("- Author: {a}\n"));
                    } else {
                        md.push_str(&format!("- 作者: {a}\n"));
                    }
                }
                if let Some(d) = &c.detail {
                    md.push_str(&format!("- {d}\n"));
                }
                if let Some(a) = &c.asset {
                    if i18n::is_en() {
                        md.push_str(&format!(
                            "- File: {} ({}; {})\n",
                            a.description.as_deref().unwrap_or("(no description)"),
                            normalize_ext(a.extension.as_deref()),
                            a.remote_id
                        ));
                    } else {
                        md.push_str(&format!(
                            "- ファイル: {}（{}、{}）\n",
                            a.description.as_deref().unwrap_or("(説明なし)"),
                            normalize_ext(a.extension.as_deref()),
                            a.remote_id
                        ));
                    }
                }
                if !c.texts.is_empty() {
                    md.push('\n');
                    for t in &c.texts {
                        md.push_str(t.trim_end());
                        md.push_str("\n\n");
                    }
                }
            }
            std::fs::write(&out, md.as_bytes())?;
            say!(
                "書き出しました: {out}（{} カード / {} バイト）",
                "Wrote {out} ({} cards / {} bytes)",
                cards.len(),
                md.len()
            );
        }

        "feed" => {
            let mut count = 50u32;
            let mut days: Option<u32> = None;
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--days" && i + 1 < rest.len() {
                    days = Some(parse_num(&rest[i + 1], "--days")?);
                    i += 2;
                } else if let Some(v) = rest[i].strip_prefix("--days=") {
                    days = Some(parse_num(v, "--days")?);
                    i += 1;
                } else if let Ok(c) = rest[i].parse::<u32>() {
                    count = c;
                    i += 1;
                } else {
                    fail!(
                        "不明な引数: {}（件数 / --days）",
                        "Unknown argument: {} (count / --days)",
                        rest[i]
                    );
                }
            }
            let cutoff = days.map(|d| timeutil::now_unix() - d as i64 * 86_400);
            let api = Api::new(token::get(&paths, false)?)?;
            let mut rows: Vec<(String, String, serde_json::Value)> = Vec::new();
            for c in api.list_courses()? {
                polite_pause();
                let Ok(list) = api.timeline(&c.id, count) else {
                    continue;
                };
                for e in list {
                    let ts = e
                        .get("timestamp")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if let (Some(cut), Some(t)) = (cutoff, timeutil::parse_rfc3339(&ts)) {
                        if t < cut {
                            continue;
                        }
                    }
                    rows.push((ts, c.name.clone(), e));
                }
            }
            rows.sort_by_key(|r| std::cmp::Reverse(r.0.clone()));

            if as_json {
                let arr: Vec<_> = rows
                    .iter()
                    .map(|(ts, course, e)| {
                        json!({
                            "timestamp": ts,
                            "course": course,
                            "type": e.get("type"),
                            "entry": e,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr)?);
                return Ok(());
            }
            for (ts, course, e) in &rows {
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
                    "{}\t{}\t{}\t{}{}\t{}\t{}",
                    ts,
                    course,
                    kind,
                    if redact {
                        redact_name(author)
                    } else {
                        author.to_string()
                    },
                    if number.is_empty() {
                        String::new()
                    } else {
                        format!(" #{number}")
                    },
                    if doc.is_empty() {
                        String::new()
                    } else {
                        format!("doc:{doc}")
                    },
                    truncate(message, 50)
                );
            }
        }

        "diff" => {
            need(rest, 2, "loilonote diff <a> <b> [--text] [--json]")?;
            let with_text = rest.iter().any(|a| a == "--text");
            let (label_a, body_a, ver_a) = load_note_source(&paths, &rest[0])?;
            let (label_b, body_b, ver_b) = load_note_source(&paths, &rest[1])?;
            let fa = diff::frames_of(&body_a);
            let fb = diff::frames_of(&body_b);
            let changes = diff::diff_frames(&fa, &fb);
            let ca = cards_of(&body_a);
            let cb = cards_of(&body_b);
            let count = |st: diff::Status| changes.iter().filter(|c| c.status == st).count();

            if as_json {
                let arr: Vec<_> = changes
                    .iter()
                    .map(|c| {
                        let text = |cards: &[note::Card], i: Option<usize>| {
                            i.and_then(|i| cards.get(i))
                                .map(|c| c.texts.join("\n"))
                                .unwrap_or_default()
                        };
                        json!({
                            "id": c.id,
                            "status": match c.status {
                                diff::Status::Added => "added",
                                diff::Status::Removed => "removed",
                                diff::Status::Changed => "changed",
                            },
                            "oldIndex": c.old_index,
                            "newIndex": c.new_index,
                            "oldText": text(&ca, c.old_index),
                            "newText": text(&cb, c.new_index),
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr)?);
                return Ok(());
            }

            say!(
                "比較: {label_a} → {label_b}",
                "Compare: {label_a} -> {label_b}"
            );
            say!(
                "バージョン: {ver_a} → {ver_b} / カード: {} → {}（+{} / -{} / 変更 {}）",
                "Version: {ver_a} -> {ver_b} / cards: {} -> {} (+{} / -{} / changed {})",
                fa.len(),
                fb.len(),
                count(diff::Status::Added),
                count(diff::Status::Removed),
                count(diff::Status::Changed)
            );
            if changes.is_empty() {
                say!("差分はありません", "No differences");
            }
            for c in &changes {
                let (tag_ja, tag_en) = match c.status {
                    diff::Status::Added => ("追加", "added"),
                    diff::Status::Removed => ("削除", "removed"),
                    diff::Status::Changed => ("変更", "changed"),
                };
                let card = c
                    .new_index
                    .and_then(|i| cb.get(i))
                    .or_else(|| c.old_index.and_then(|i| ca.get(i)));
                let kind = card.map(|c| c.kind.as_str()).unwrap_or("?");
                let idx = c.new_index.or(c.old_index).unwrap_or(0) + 1;
                let summary = card
                    .and_then(|c| {
                        c.texts
                            .first()
                            .map(|t| truncate(t, 60))
                            .or_else(|| c.detail.clone())
                    })
                    .unwrap_or_default();
                say!(
                    "[{tag_ja}] #{idx} {kind} {summary}",
                    "[{tag_en}] #{idx} {kind} {summary}"
                );
                if with_text && c.status == diff::Status::Changed {
                    if let Some(o) = c.old_index.and_then(|i| ca.get(i)) {
                        for t in &o.texts {
                            for line in t.lines() {
                                println!("- {line}");
                            }
                        }
                    }
                    if let Some(n) = c.new_index.and_then(|i| cb.get(i)) {
                        for t in &n.texts {
                            for line in t.lines() {
                                println!("+ {line}");
                            }
                        }
                    }
                }
            }
        }

        "open" => {
            need(
                rest,
                1,
                "loilonote open <file.lnnote> [--inspect] [--limit N]",
            )?;
            let range = parse_card_range(&rest[1..])?;
            let raw = std::fs::read(&rest[0])?;
            let parsed = note::parse_note(&raw)?;
            let body = parsed
                .body
                .get("entire_body")
                .cloned()
                .unwrap_or_else(|| parsed.body.clone());
            if rest.iter().any(|a| a == "--inspect") {
                inspect_note(&rest[0], raw.len(), &parsed);
            } else {
                print_cards(&body, &rest[0], &parsed.version, range);
            }
        }

        // 提出物・資料・タイムライン
        "unsubmitted" => {
            let api = Api::new(token::get(&paths, false)?)?;
            let now = timeutil::now_unix();
            let mut rows: Vec<(bool, i64, String, serde_json::Value)> = Vec::new();
            for c in api.list_courses()? {
                polite_pause();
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
                say!("未提出はありません", "Nothing is unsubmitted");
            }
            for (expired, _, course, s) in &rows {
                println!(
                    "[{}] {}\t#{}\t{}\t{}",
                    if *expired {
                        i18n::pick("期限切れ", "Expired")
                    } else {
                        i18n::pick("期限内", "Open")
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
                    if submitted {
                        i18n::pick("提出済", "Submitted")
                    } else {
                        i18n::pick("未提出", "Unsubmitted")
                    },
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
                say!("資料箱は空です", "No materials");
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
                    if redact {
                        redact_name(author)
                    } else {
                        author.to_string()
                    },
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
            print_cards(&body, &rest[0], &parsed.version, None);
        }

        // ---------------- 提出用 .lnfragment ----------------
        "fragment" => {
            need(
                rest,
                1,
                "loilonote fragment <noteId|file> [--out file] [--cards 0,1,2]",
            )?;
            let (out, keep, _) =
                parse_fragment_flags(&rest[1..], format!("{}.lnfragment", rest[0]))?;
            let note = if std::path::Path::new(&rest[0]).exists() {
                note::parse_note(&std::fs::read(&rest[0])?)?
            } else {
                let api = Api::new(token::get(&paths, false)?)?;
                api.download_note(&rest[0])?
            };
            report_issues(&note::check_note(&note.body));
            let body = note::build_fragment_body(&note.body, keep.as_deref());
            let zip = note::build_fragment(&body)?;
            std::fs::write(&out, &zip)?;
            let n = body
                .get("frames")
                .and_then(|v| v.as_array())
                .map(|v| v.len())
                .unwrap_or(0);
            say!(
                "保存しました: {out}（{n} カード / {} バイト）",
                "Saved {out} ({n} cards / {} bytes)",
                zip.len()
            );
        }

        "check" => {
            need(rest, 1, "loilonote check <noteId|file>")?;
            let body = if std::path::Path::new(&rest[0]).exists() {
                let raw = std::fs::read(&rest[0])?;
                let parsed = note::parse_note(&raw)?;
                parsed
                    .body
                    .get("entire_body")
                    .cloned()
                    .unwrap_or(parsed.body)
            } else {
                let api = Api::new(token::get(&paths, false)?)?;
                api.download_note(&rest[0])?.body
            };
            let issues = note::check_note(&body);
            if issues.is_empty() {
                say!(
                    "OK: 提出できる構造です",
                    "OK: the structure can be submitted"
                );
            } else {
                report_issues(&issues);
            }
            let cards = cards_of(&body).len();
            say!(
                "カード {cards} 枚 / features: {}",
                "Cards: {cards} / features: {}",
                body.get("features")
                    .and_then(|v| v.as_array())
                    .map(|a| a
                        .iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", "))
                    .unwrap_or_default()
            );
        }

        "submit" => {
            need(
                rest,
                3,
                "loilonote submit <noteId> <courseId> <number> [--cards 0,1] [--send]",
            )?;
            let (_, keep, send) = parse_fragment_flags(&rest[3..], String::new())?;
            if send {
                safety::check_write("提出", "submit")?;
            }
            let api = Api::new(token::get(&paths, false)?)?;
            let note = api.download_note(&rest[0])?;
            let issues = note::check_note(&note.body);
            report_issues(&issues);

            let frames = note
                .body
                .pointer("/data/frames")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut targets: Vec<usize> = match &keep {
                Some(k) => k.iter().copied().filter(|i| *i < frames.len()).collect(),
                None => (0..frames.len()).collect(),
            };
            if targets.is_empty() {
                targets.push(0);
            }
            targets.truncate(30); // 多すぎると遅い

            let body = note::build_fragment_body(&note.body, Some(&targets));
            let zip = note::build_fragment(&body)?;
            say!(
                "提出データ: {} カード / {} バイト（{}）",
                "Submission data: {} cards / {} bytes (#{})",
                body.get("frames")
                    .and_then(|v| v.as_array())
                    .map(|v| v.len())
                    .unwrap_or(0),
                zip.len(),
                rest[2]
            );

            if !send {
                say!(
                    "サムネイル対象: {} 枚（index: {}）",
                    "Thumbnail targets: {} (indexes: {})",
                    targets.len(),
                    targets
                        .iter()
                        .take(10)
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                );
                say!(
                    "[ドライラン] 送信していません。実行するには --send を付けてください",
                    "[dry-run] Nothing was sent. Add --send to submit."
                );
                return Ok(());
            }

            // 白いサムネイル（240x180 / 480x360）をアップロード
            let mut thumbs = Vec::new();
            for (n, idx) in targets.iter().enumerate() {
                let small =
                    api.upload_generic_file(png::solid_png(240, 180, [255, 255, 255]), ".png")?;
                let medium =
                    api.upload_generic_file(png::solid_png(480, 360, [255, 255, 255]), ".png")?;
                thumbs.push(json!({
                    "index": idx,
                    "small": small.get("id").cloned().unwrap_or(small),
                    "medium": medium.get("id").cloned().unwrap_or(medium),
                }));
                say!(
                    "  サムネイル {}/{}（カード {}）",
                    "  Thumbnail {}/{} (card {})",
                    n + 1,
                    targets.len(),
                    idx
                );
            }

            let res = api.submit(&rest[1], &rest[2], zip, &json!(thumbs))?;
            say!(
                "提出しました: {}",
                "Submitted: {}",
                truncate(&res.to_string(), 300)
            );
        }

        "search" => {
            need(rest, 1, "loilonote search <keyword>")?;
            let kw = &rest[0];
            let api = Api::new(token::get(&paths, false)?)?;
            let mut hit = 0;
            for c in api.list_courses()? {
                polite_pause();
                let Ok(list) = api.list_notes(&c.id) else {
                    continue;
                };
                for n in &list {
                    let name = n.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                    if name.contains(kw.as_str()) {
                        println!(
                            "{}\t{}\t{}\t{}",
                            c.name,
                            n.get("id").map(value_text).unwrap_or_else(|| "-".into()),
                            n.get("updated_at").and_then(|v| v.as_str()).unwrap_or("-"),
                            name
                        );
                        hit += 1;
                    }
                }
            }
            if hit == 0 {
                say!("ノート名に該当なし", "No matching note names");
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
            safety::check_write("ノート作成", "create note")?;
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
            say!(
                "作成しました: id={} name={}",
                "Created: id={} name={}",
                id,
                name
            );
            say!("  読む: loilonote read {}", "  Read: loilonote read {}", id);
        }

        "append" => {
            need(
                rest,
                3,
                "loilonote append <noteId> <courseId> <text...> [--force]",
            )?;
            let force = rest.iter().any(|a| a == "--force");
            let args: Vec<String> = rest.iter().filter(|a| *a != "--force").cloned().collect();
            safety::check_write("ノート更新", "update note")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let me = whoami(&paths, &api)?;
            let note_id = &args[0];
            let course_id = &args[1];
            let text = args[2..].join(" ");
            let author = me.id_str().zip(me.name.clone());
            let author_ref = author.as_ref().map(|(id, n)| (id.as_str(), n.as_str()));
            let backup = api.update_note(
                note_id,
                course_id,
                &paths,
                force,
                |body: &mut serde_json::Value| {
                    let data = body
                        .get_mut("data")
                        .and_then(|d| d.as_object_mut())
                        .ok_or_else(|| {
                            anyhow!(i18n::pick("body.data がありません", "body.data is missing"))
                        })?;
                    let frames = data
                        .entry("frames")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .ok_or_else(|| {
                            anyhow!(i18n::pick(
                                "frames が配列ではありません",
                                "frames is not an array"
                            ))
                        })?;
                    let index = frames.len();
                    frames.push(note::make_card(&text, "title", author_ref, index));
                    Ok(())
                },
            )?;
            say!("カードを追加しました: \"{text}\"", "Card added: \"{text}\"");
            say!("  バックアップ: {backup}", "  Backup: {backup}");
        }

        "set" => {
            need(
                rest,
                4,
                "loilonote set <noteId> <courseId> <index> <text...> [--force]",
            )?;
            let force = rest.iter().any(|a| a == "--force");
            let args: Vec<String> = rest.iter().filter(|a| *a != "--force").cloned().collect();
            let rest = &args[..];
            safety::check_write("ノート更新", "update note")?;
            let index: usize = rest[2].parse().map_err(|_| {
                anyhow!(format!(
                    "{}{}",
                    i18n::pick("index は 0 以上の整数: ", "index must be an integer >= 0: "),
                    rest[2]
                ))
            })?;
            let api = Api::new(token::get(&paths, false)?)?;
            let note_id = &rest[0];
            let course_id = &rest[1];
            let text = rest[3..].join(" ");
            let backup = api.update_note(
                note_id,
                course_id,
                &paths,
                force,
                |body: &mut serde_json::Value| {
                    let frames = body
                        .get_mut("data")
                        .and_then(|d| d.get_mut("frames"))
                        .and_then(|f| f.as_array_mut())
                        .ok_or_else(|| {
                            anyhow!(i18n::pick("frames がありません", "frames is missing"))
                        })?;
                    let total = frames.len();
                    let f = frames.get_mut(index).ok_or_else(|| {
                        anyhow!(if i18n::is_en() {
                            format!("Card {index} does not exist ({total} cards)")
                        } else {
                            format!("カード {index} がありません（全 {total} 枚）")
                        })
                    })?;
                    let gadgets = f
                        .as_object_mut()
                        .ok_or_else(|| {
                            anyhow!(i18n::pick(
                                "カードがオブジェクトではありません",
                                "card is not an object"
                            ))
                        })?
                        .entry("gadgets")
                        .or_insert_with(|| json!({}));
                    let g = gadgets.as_object_mut().ok_or_else(|| {
                        anyhow!(i18n::pick(
                            "gadgets がオブジェクトではありません",
                            "gadgets is not an object"
                        ))
                    })?;
                    let title = g
                        .entry("title")
                        .or_insert_with(|| json!({ "attributes": [] }));
                    title
                        .as_object_mut()
                        .ok_or_else(|| {
                            anyhow!(i18n::pick(
                                "title がオブジェクトではありません",
                                "title is not an object"
                            ))
                        })?
                        .insert("text".into(), json!(text));
                    Ok(())
                },
            )?;
            say!(
                "カード {index} を書き換えました: \"{text}\"",
                "Card {index} updated: \"{text}\""
            );
            say!("  バックアップ: {backup}", "  Backup: {backup}");
        }

        "rename" => {
            need(rest, 2, "loilonote rename <noteId> <newName...> [--force]")?;
            let force = rest.iter().any(|a| a == "--force");
            let args: Vec<String> = rest.iter().filter(|a| *a != "--force").cloned().collect();
            safety::check_write("名前変更", "rename")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let raw = api.download_note_raw(&args[0])?;
            let parsed = note::parse_note(&raw)?;
            api::check_authors(&paths, &api, &parsed.body, force)?;
            let backup = api::backup_note(&paths, &args[0], &raw)?;
            let name = args[1..].join(" ");
            api.rename(&args[0], &name)?;
            say!(
                "名前を変更しました: {name}（バックアップ: {backup}）",
                "Renamed: {name} (backup: {backup})"
            );
        }

        "delete" => {
            need(rest, 1, "loilonote delete <noteId> --yes [--force]")?;
            let yes = rest.iter().any(|a| a == "--yes");
            let force = rest.iter().any(|a| a == "--force");
            if !yes {
                fail!(
                    "削除は取り消せません。--yes を付けてください（実行前にバックアップします）",
                    "Deleting cannot be undone. Add --yes (a backup is saved first)"
                );
            }
            safety::check_write("ノート削除", "delete")?;
            let api = Api::new(token::get(&paths, false)?)?;
            let raw = api.download_note_raw(&rest[0])?;
            let parsed = note::parse_note(&raw)?;
            api::check_authors(&paths, &api, &parsed.body, force)?;
            let backup = api::backup_note(&paths, &rest[0], &raw)?;
            api.delete(&rest[0])?;
            say!(
                "削除しました: {}（バックアップ: {backup}）",
                "Deleted: {} (backup: {backup})",
                rest[0]
            );
        }

        "restore" => {
            need(
                rest,
                2,
                "loilonote restore <backup.lnnote> <noteId> [courseId] [--force]",
            )?;
            let force = rest.iter().any(|a| a == "--force");
            let args: Vec<String> = rest.iter().filter(|a| *a != "--force").cloned().collect();
            let raw = std::fs::read(&args[0])?;
            let backup = note::parse_note(&raw)?;
            let course_id = args.get(2).cloned().unwrap_or_default();
            let saved = backup.body.clone();

            let api = Api::new(token::get(&paths, false)?)?;
            let pre = api.update_note(&args[1], &course_id, &paths, force, |body| {
                *body = saved.clone();
                Ok(())
            })?;
            say!(
                "復元しました: {}（復元前のバックアップ: {pre}）",
                "Restored: {} (backup of the previous state: {pre})",
                args[0]
            );
            say!(
                "  確認: loilonote diff {pre} {}",
                "  Check: loilonote diff {pre} {}",
                args[1]
            );
        }

        other => {
            fail!(
                "不明なコマンド: {other}（--help を参照）",
                "Unknown command: {other} (see --help)"
            );
        }
    }

    Ok(())
}

fn print_cards(
    body: &serde_json::Value,
    label: &str,
    version: &str,
    range: Option<(usize, usize)>,
) {
    let cards = cards_of(body);
    let total = cards.len();
    let (from, to) = range.unwrap_or((0, total));
    let shown = cards.iter().filter(|c| c.index >= from && c.index < to);
    let shown_count = shown.clone().count();
    if range.is_some() {
        say!(
            "ノート {}（version {}）— {}/{} カード（{}〜{}）",
            "Note {} (version {}) — {}/{} cards ({}..{})",
            label,
            version,
            shown_count,
            total,
            from + 1,
            to.min(total)
        );
    } else {
        say!(
            "ノート {}（version {}）— {} カード",
            "Note {} (version {}) — {} cards",
            label,
            version,
            total
        );
    }
    for c in cards.iter().filter(|c| c.index >= from && c.index < to) {
        say!(
            "\n──── カード {}/{} [{}]{}",
            "\n──── Card {}/{} [{}]{}",
            c.index + 1,
            cards.len(),
            c.kind,
            c.author
                .as_ref()
                .map(|a| format!(" by {a}"))
                .unwrap_or_default()
        );
        if let Some(d) = &c.detail {
            println!("  → {d}");
        }
        if c.texts.is_empty() && c.detail.is_none() {
            say!(
                "  (テキストなし){}",
                "  (no text){}",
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
    let unwrapped = note
        .body
        .get("entire_body")
        .cloned()
        .unwrap_or_else(|| note.body.clone());
    let body = &unwrapped;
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

    say!("ノート {id}（{} バイト）", "Note {id} ({} bytes)", bytes);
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
            .unwrap_or_else(|| i18n::pick("(なし)", "(none)").into())
    );
    println!(
        "body   : format={} version={}",
        body.get("format").and_then(|v| v.as_str()).unwrap_or("-"),
        body.get("version").and_then(|v| v.as_str()).unwrap_or("-")
    );
    println!("features: [{features}]");
    say!("frames : {} 枚", "frames : {}", frames.len());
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
        node.name
            .as_deref()
            .unwrap_or_else(|| i18n::pick("(無名)", "(untitled)")),
        node.id
    );
    for d in &node.documents {
        println!(
            "{}  - {} [{}] {}",
            indent,
            d.get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| i18n::pick("(無名)", "(untitled)")),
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

fn parse_num<T: std::str::FromStr>(s: &str, flag: &str) -> Result<T> {
    s.parse().map_err(|_| {
        anyhow!(if i18n::is_en() {
            format!("{flag} must be a number: {s}")
        } else {
            format!("{flag} は数値で指定してください: {s}")
        })
    })
}

/// `--days N` / `--limit N` を読む（順不同）
fn parse_days_limit(args: &[String]) -> Result<(Option<u32>, Option<usize>)> {
    let mut days = None;
    let mut limit = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--days" && i + 1 < args.len() {
            days = Some(parse_num(&args[i + 1], "--days")?);
            i += 2;
        } else if let Some(v) = args[i].strip_prefix("--days=") {
            days = Some(parse_num(v, "--days")?);
            i += 1;
        } else if args[i] == "--limit" && i + 1 < args.len() {
            limit = Some(parse_num(&args[i + 1], "--limit")?);
            i += 2;
        } else if let Some(v) = args[i].strip_prefix("--limit=") {
            limit = Some(parse_num(v, "--limit")?);
            i += 1;
        } else {
            fail!(
                "不明な引数: {}（--days / --limit）",
                "Unknown argument: {} (--days / --limit)",
                args[i]
            );
        }
    }
    Ok((days, limit))
}

fn note_timestamp(n: &serde_json::Value) -> Option<i64> {
    n.get("updated_at")
        .or_else(|| n.get("metadata_updated_at"))
        .and_then(|v| v.as_str())
        .and_then(timeutil::parse_rfc3339)
}

fn recent_notes(
    list: Vec<serde_json::Value>,
    days: Option<u32>,
    limit: Option<usize>,
) -> Vec<serde_json::Value> {
    let mut out = list;
    if let Some(d) = days {
        let cutoff = timeutil::now_unix() - d as i64 * 86_400;
        out.retain(|n| note_timestamp(n).map(|t| t >= cutoff).unwrap_or(false));
    }
    if let Some(l) = limit {
        out.truncate(l);
    }
    out
}

fn normalize_ext(ext: Option<&str>) -> String {
    match ext {
        Some(e) if !e.is_empty() && !e.starts_with('.') => format!(".{e}"),
        Some(e) => e.to_string(),
        None => String::new(),
    }
}

fn safe_name(name: &str, fallback: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    out = out.trim().trim_matches('.').to_string();
    if out.is_empty() {
        fallback.to_string()
    } else {
        out.chars().take(80).collect()
    }
}

/// ファイルパスかノートIDから body を読む（.lnfragment は entire_body を展開）
fn load_note_source(paths: &Paths, src: &str) -> Result<(String, serde_json::Value, String)> {
    let note = if std::path::Path::new(src).exists() {
        note::parse_note(&std::fs::read(src)?)?
    } else {
        let api = Api::new(token::get(paths, false)?)?;
        api.download_note(src)?
    };
    let body = unwrap_body(note.body);
    Ok((src.to_string(), body, note.version))
}

fn unwrap_body(body: serde_json::Value) -> serde_json::Value {
    match body.get("entire_body").cloned() {
        Some(inner) => inner,
        None => body,
    }
}

/// `--limit N` または `--range A-B`（1始まり・両端含む）を読む
fn parse_card_range(args: &[String]) -> Result<Option<(usize, usize)>> {
    let mut range = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--limit" && i + 1 < args.len() {
            let n: usize = parse_num(&args[i + 1], "--limit")?;
            range = Some((0, n));
            i += 2;
        } else if let Some(v) = args[i].strip_prefix("--limit=") {
            range = Some((0, parse_num(v, "--limit")?));
            i += 1;
        } else if args[i] == "--range" && i + 1 < args.len() {
            range = Some(parse_range(&args[i + 1])?);
            i += 2;
        } else if let Some(v) = args[i].strip_prefix("--range=") {
            range = Some(parse_range(v)?);
            i += 1;
        } else {
            fail!(
                "不明な引数: {}（--limit / --range）",
                "Unknown argument: {} (--limit / --range)",
                args[i]
            );
        }
    }
    Ok(range)
}

fn parse_range(s: &str) -> Result<(usize, usize)> {
    let (a, b) = s.split_once('-').ok_or_else(|| {
        anyhow!(i18n::pick("--range は A-B の形: ", "--range must be A-B: ").to_string() + s)
    })?;
    let a: usize = parse_num(a, "--range")?;
    let b: usize = parse_num(b, "--range")?;
    if a == 0 || b < a {
        fail!(
            "--range は 1 始まりで A<=B にしてください: {s}",
            "--range is 1-based and needs A<=B: {s}"
        );
    }
    Ok((a - 1, b))
}

/// 授業をまたぐ連続リクエストの間隔（LOILONOTE_NO_THROTTLE=1 で無効）
fn polite_pause() {
    if std::env::var("LOILONOTE_NO_THROTTLE")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return;
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
}

/// 名前を「池***」のように伏せる
fn redact_name(s: &str) -> String {
    let mut it = s.chars();
    match it.next() {
        Some(c) => format!("{c}{}", "*".repeat(it.count().max(1))),
        None => String::new(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out.replace('\n', " ")
}

/// `--out` / `--cards` / `--send` を読む
fn parse_fragment_flags(
    args: &[String],
    default_out: String,
) -> Result<(String, Option<Vec<usize>>, bool)> {
    let mut out = default_out;
    let mut keep: Option<Vec<usize>> = None;
    let mut send = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--out" && i + 1 < args.len() {
            out = args[i + 1].clone();
            i += 2;
        } else if a == "--cards" && i + 1 < args.len() {
            keep = Some(parse_indexes(&args[i + 1])?);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--out=") {
            out = v.to_string();
            i += 1;
        } else if let Some(v) = a.strip_prefix("--cards=") {
            keep = Some(parse_indexes(v)?);
            i += 1;
        } else if a == "--send" {
            send = true;
            i += 1;
        } else {
            fail!(
                "不明な引数: {a}（--out / --cards / --send のみ）",
                "Unknown argument: {a} (only --out / --cards / --send)"
            );
        }
    }
    Ok((out, keep, send))
}

fn parse_indexes(s: &str) -> Result<Vec<usize>> {
    let mut v: Vec<usize> = Vec::new();
    for part in s.split(',') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        v.push(t.parse().map_err(|_| {
            anyhow!(format!(
                "{}{}",
                i18n::pick(
                    "カード番号は 0 以上の整数: ",
                    "Card index must be an integer >= 0: "
                ),
                t
            ))
        })?);
    }
    if v.is_empty() {
        return Err(anyhow!(i18n::pick(
            "--cards にカード番号がありません",
            "--cards has no card numbers"
        )));
    }
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

fn report_issues(issues: &[String]) {
    for i in issues {
        println!("⚠ {i}");
    }
}

fn whoami(paths: &Paths, api: &Api) -> Result<Me> {
    let cookies = auth::cookies_for_api(paths)?;
    api.whoami(&cookies)?.ok_or_else(|| {
        anyhow!(i18n::pick(
            "自分の情報が取得できません（`loilonote login` でログインし直してください）",
            "Could not fetch your account (run `loilonote login` again)"
        ))
    })
}

fn need(args: &[String], n: usize, usage: &str) -> Result<()> {
    if args.len() < n {
        fail!(
            "引数が足りません。\n  {usage}",
            "Not enough arguments.\n  {usage}"
        );
    }
    Ok(())
}

fn print_help() {
    if i18n::is_en() {
        print_help_en();
        return;
    }
    println!(
        "loilonote — ロイロノート 非公式 CLI

読み取り:
  loilonote courses [--json]                 授業一覧
  loilonote notes <courseId> [--days N] [--limit N] [--json]  ノート一覧
  loilonote read <noteId> [--json] [--limit N] [--range A-B]  カード本文
  loilonote search <keyword>                 ノート名を検索
  loilonote whoami [--json]                  自分の情報

提出物・資料・タイムライン:
  loilonote unsubmitted [--json]             全授業の未提出
  loilonote recent [days] [--limit N]        全授業の直近ノート（既定7日）
  loilonote assignments <courseId> [--json]  提出物の一覧
  loilonote materials <courseId> [--json]    資料箱（再帰）
  loilonote timeline <courseId> [count]      タイムライン
  loilonote doc <documentId> [--json]        資料を読む（.lnfragment）

提出用:
  loilonote fragment <noteId|file> [--out f] [--cards 0,1]  .lnfragment を作る
  loilonote check <noteId|file>                           提出できる構造か確認
  loilonote submit <noteId> <courseId> <n> [--cards ..]   提出（既定はドライラン、--send で送信）

ノートの構造を調べる:
  loilonote body <noteId>                    ノートの body を JSON で表示
  loilonote inspect <noteId>                 構造の要約（型・gadget・tree）
  loilonote dump <noteId> [--out file]       .lnnote を保存
  loilonote open <file> [--inspect]          ローカルの .lnnote / .lnfragment を表示
  loilonote find <noteId> <keyword>          カード本文を検索
  loilonote diff <a> <b> [--text]           ノート同士の差分（ファイル / ID）
  loilonote assets <noteId> [--json]         カード内のファイル一覧
  loilonote asset <noteId> <index> [--out f] ファイルを保存（index は 0 始まり）
  loilonote asset <noteId> --all [--out-dir d] 全ファイルを保存
  loilonote outline <noteId> [--text]        カード一覧（index / 種類 / 内容）
  loilonote stats <noteId> [--json]          枚数・作者・文字数・ファイル数
  loilonote export <noteId> [--out f.md]     Markdown に書き出す
  loilonote feed [count] [--days N] [--json] 全授業のタイムラインをまとめる

安全設定:
  --allow-write                              書き込み・削除・提出を許可（既定は Safe Mode）
  --redact                                   他人の名前を伏せる（timeline / feed / export）
  --force                                    共有ノートなど他人のカードを含む場合も続行

書き込み:
  loilonote new <courseId> <name> [text...]           新規ノート
  loilonote append <noteId> <courseId> <text...>      カードを追加
  loilonote set <noteId> <courseId> <index> <text...> カードを書き換え
  loilonote restore <backup> <noteId> [courseId]     バックアップから復元
  loilonote rename <noteId> <newName...>              名前変更（バックアップあり）
  loilonote delete <noteId> --yes                    削除（危険・バックアップあり）

認証:
  loilonote login      ブラウザでログイン
  loilonote status     セッション / token / API を確認
  loilonote refresh    トークン更新（Cookie があればブラウザ不要）
  loilonote logout     ログイン情報を削除

環境変数:
  LOILONOTE_HOME           保存先（既定 ~/.loilonote）
  LOILONOTE_BROWSER        Chromium の実行ファイル
  LOILONOTE_PROFILE        ブラウザプロファイル
  LOILONOTE_LANG           ja / en（--lang en でも可）
  LOILONOTE_ALLOW_WRITE=1  書き込みを許可（--allow-write でも可）

書き込み時は ~/.loilonote/backups/ に元データを保存します（削除・改名を除く）。"
    );
}

fn print_help_en() {
    println!(
        "loilonote — unofficial LoiLoNote CLI

Read:
  loilonote courses [--json]                 List courses
  loilonote notes <courseId> [--days N] [--limit N] [--json]  List notes
  loilonote read <noteId> [--json]           Show card text
  loilonote search <keyword>                 Search note names
  loilonote whoami [--json]                  Show your account

Assignments, materials, timeline:
  loilonote unsubmitted [--json]             All unsubmitted assignments
  loilonote recent [days] [--limit N]        Recent notes across courses (default 7 days)
  loilonote assignments <courseId> [--json]  List assignments
  loilonote materials <courseId> [--json]    Materials tree (recursive)
  loilonote timeline <courseId> [count]      Timeline
  loilonote doc <documentId> [--json]        Read a document (.lnfragment)

Submission:
  loilonote fragment <noteId|file> [--out f] [--cards 0,1]  Build .lnfragment
  loilonote check <noteId|file>                            Validate the structure
  loilonote submit <noteId> <courseId> <n> [--cards ..]    Submit (dry-run unless --send)

Inspect notes:
  loilonote body <noteId>                    Print the note body as JSON
  loilonote inspect <noteId>                 Structure summary (types/gadgets/tree)
  loilonote dump <noteId> [--out file]       Save .lnnote
  loilonote open <file> [--inspect]          Open a local .lnnote / .lnfragment
  loilonote find <noteId> <keyword>          Search card text
  loilonote diff <a> <b> [--text]           Diff two notes (file / ID)
  loilonote assets <noteId> [--json]         List files inside cards
  loilonote asset <noteId> <index> [--out f] Save one file (0-based index)
  loilonote asset <noteId> --all [--out-dir d]  Save all files
  loilonote outline <noteId> [--text]        Card list (index/type/summary)
  loilonote stats <noteId> [--json]          Counts, authors, characters, files
  loilonote export <noteId> [--out f.md]     Export to Markdown
  loilonote feed [count] [--days N] [--json] Merged timeline across courses

Safety:
  --allow-write  Allow write/delete/submit (Safe Mode is the default)
  --redact       Mask other people's names (timeline / feed / export)
  --force        Proceed even on shared notes with cards by other users

Write:
  loilonote new <courseId> <name> [text...]           Create a note
  loilonote append <noteId> <courseId> <text...>      Append a card
  loilonote set <noteId> <courseId> <index> <text...> Rewrite a card
  loilonote restore <backup> <noteId> [courseId]     Restore from a backup
  loilonote rename <noteId> <newName...>              Rename (keeps a backup)
  loilonote delete <noteId> --yes                     Delete (dangerous, keeps a backup)

Auth:
  loilonote login      Sign in with a browser
  loilonote status     Session / token / API checks
  loilonote refresh    Refresh the token (no browser if the cookie is valid)
  loilonote logout     Remove saved login data

Environment:
  LOILONOTE_HOME      Data directory (default: ~/.loilonote)
  LOILONOTE_BROWSER   Chromium executable
  LOILONOTE_PROFILE   Browser profile
  LOILONOTE_LANG      ja / en (or use --lang en)
  LOILONOTE_ALLOW_WRITE=1  Enable writes (or use --allow-write)

Writes back up the original .lnnote under ~/.loilonote/backups/ (except delete/rename)."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_note_timestamp() {
        let n = json!({ "updated_at": "2026-11-30T14:59:59.000+09:00" });
        assert_eq!(note_timestamp(&n), Some(1_796_018_399));
        assert_eq!(note_timestamp(&json!({})), None);
    }

    #[test]
    fn applies_limit_to_recent_notes() {
        let list = vec![json!({ "id": 1 }), json!({ "id": 2 })];
        assert_eq!(recent_notes(list.clone(), None, Some(1)).len(), 1);
        assert_eq!(recent_notes(list, None, None).len(), 2);
    }

    #[test]
    fn parses_days_and_limit_flags() {
        let args = vec!["--days=7".to_string(), "--limit".into(), "5".into()];
        let (days, limit) = parse_days_limit(&args).unwrap();
        assert_eq!((days, limit), (Some(7), Some(5)));
    }

    #[test]
    fn parses_card_ranges() {
        assert_eq!(parse_range("2-5").unwrap(), (1, 5));
        assert!(parse_range("0-3").is_err());
        assert!(parse_range("5-2").is_err());
        assert!(parse_range("x").is_err());
        let args = vec!["--limit".to_string(), "10".into()];
        assert_eq!(parse_card_range(&args).unwrap(), Some((0, 10)));
        assert_eq!(parse_card_range(&[]).unwrap(), None);
    }

    #[test]
    fn redacts_names() {
        assert_eq!(redact_name("池田慶泰"), "池***");
        assert_eq!(redact_name("John Smith"), "J*********");
        assert_eq!(redact_name(""), "");
    }

    #[test]
    fn normalizes_extensions() {
        assert_eq!(normalize_ext(Some(".pdf")), ".pdf");
        assert_eq!(normalize_ext(Some("png")), ".png");
        assert_eq!(normalize_ext(None), "");
    }

    #[test]
    fn sanitizes_asset_names() {
        assert_eq!(safe_name("故郷/本文:1", "x"), "故郷_本文_1");
        assert_eq!(safe_name("  .  ", "fallback"), "fallback");
        assert_eq!(safe_name("a*b?c", "x"), "a_b_c");
    }
}
