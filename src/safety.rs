//! Safe Mode（既定は読み取り専用）
//!
//! 書き込み・削除・提出は `--allow-write` か
//! `LOILONOTE_ALLOW_WRITE=1` を明示した場合だけ許可する。

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, Result};

use crate::i18n;

static ALLOW_WRITE: AtomicBool = AtomicBool::new(false);

pub fn init(args: &mut Vec<String>) {
    let allow = std::env::var("LOILONOTE_ALLOW_WRITE")
        .ok()
        .map(|v| is_true(&v))
        .unwrap_or(false);
    ALLOW_WRITE.store(allow, Ordering::Relaxed);

    // フラグはどこに置いてもよい（コマンド引数から取り除く）
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--allow-write" {
            args.remove(i);
            ALLOW_WRITE.store(true, Ordering::Relaxed);
            continue;
        }
        i += 1;
    }
}

pub fn allow_write() -> bool {
    ALLOW_WRITE.load(Ordering::Relaxed)
}

/// 書き込み系APIの入口で呼ぶ。許可がなければエラー。
pub fn check_write(ja_action: &str, en_action: &str) -> Result<()> {
    if allow_write() {
        return Ok(());
    }
    Err(anyhow!(if i18n::is_en() {
        format!(
            "Write operation '{en_action}' is disabled by Safe Mode. Add --allow-write or set LOILONOTE_ALLOW_WRITE=1."
        )
    } else {
        format!(
            "Safe Mode のため書き込み「{ja_action}」は無効です。--allow-write を付けるか LOILONOTE_ALLOW_WRITE=1 を設定してください。"
        )
    }))
}

fn is_true(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_boolean_values() {
        assert!(is_true("1"));
        assert!(is_true("TRUE"));
        assert!(is_true("yes"));
        assert!(!is_true("0"));
        assert!(!is_true("no"));
    }
}
