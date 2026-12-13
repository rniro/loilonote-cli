//! ログイン / トークン更新（Chromium を CDP で操作）

use std::time::Duration;

use anyhow::{anyhow, Result};

use crate::api::{cookie_header, load_cookies, save_cookies, verify_token};
use crate::browser::Browser;
use crate::config::{Paths, APP_URL, LOGIN_URL};
use crate::token;

/// ヘッドレスでアプリを開き、API が通る auth_token を取り直す
pub fn refresh(paths: &Paths) -> Result<String> {
    if !paths.profile().exists() {
        return Err(anyhow!(
            "未ログインです。まず `loilonote login` を実行してください"
        ));
    }
    let mut b = Browser::launch(&paths.profile(), true)?;
    let result = (|| -> Result<String> {
        b.navigate(APP_URL)?;
        let tk = b
            .wait_for_token(Duration::from_secs(60), verify_token)?
            .ok_or_else(|| {
                anyhow!("auth_token を取得できませんでした。`loilonote login` でログインし直してください")
            })?;
        token::save(paths, &tk)?;
        let cookies = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"])?;
        save_cookies(paths, &cookies)?;
        Ok(tk)
    })();
    b.close();
    result
}

/// ブラウザを開いて人間にログインしてもらい、完了を検知して保存する
pub fn login(paths: &Paths) -> Result<String> {
    paths.ensure()?;
    let mut b = Browser::launch(&paths.profile(), false)?;

    println!("─────────────────────────────────────────────");
    println!(" Chromium でログインしてください（Chrome のインストールは不要）。");
    println!();
    println!("   ・Google でログイン  … 学校の Google アカウントを選択");
    println!("   ・ロイロでログイン  … 学校ID / ユーザーID / パスワード");
    println!("   ・Microsoft でログイン");
    println!();
    let timeout = std::env::var("LOILONOTE_LOGIN_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(600);

    println!(
        " ログインを検知すると自動で保存します（最大{}分）。中止は Ctrl+C。",
        timeout / 60
    );
    println!("─────────────────────────────────────────────");

    let result = (|| -> Result<String> {
        b.navigate(LOGIN_URL)?;
        let tk = b
            .wait_for_token(Duration::from_secs(timeout), verify_token)?
            .ok_or_else(|| anyhow!("ログインを検知できませんでした（タイムアウト）"))?;
        token::save(paths, &tk)?;
        let cookies = b.cookies(&["https://n.loilo.tv", "https://loilonote.app"])?;
        save_cookies(paths, &cookies)?;
        Ok(tk)
    })();
    b.close();
    let tk = result?;

    println!();
    println!("✔ ログインを検知しました（API で認証を確認済み）。");
    println!(
        "  token : {}…（約24時間有効・自動更新）",
        &tk[..tk.len().min(6)]
    );
    println!("  保存先: {}", paths.home.display());
    println!();
    println!("次のコマンドで試せます:");
    println!("  loilonote courses");
    println!("  loilonote notes <courseId>");
    println!("  loilonote read <noteId>");
    Ok(tk)
}

/// 現在のログイン状態
pub fn status(paths: &Paths) -> Result<bool> {
    if !paths.profile().exists() {
        println!("未ログイン（プロファイルなし）");
        return Ok(false);
    }
    match token::load(paths) {
        Some(tk) if verify_token(&tk) => {
            println!("ログイン済み（token: {}…）", &tk[..tk.len().min(6)]);
            Ok(true)
        }
        _ => {
            println!("未ログイン（トークンなし・要 `loilonote login`）");
            Ok(false)
        }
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
