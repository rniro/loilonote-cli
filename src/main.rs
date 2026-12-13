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
            let cards = cards_of(&note.body);
            println!(
                "ノート {}（format {}）— {} カード",
                rest[0],
                note.version,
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
