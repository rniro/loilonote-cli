//! 表示言語（日本語 / English）
//!
//! `--lang en` または `LOILONOTE_LANG=en` で英語表示になる。
//! データ（授業名・ノート名・カード本文）は元の言語のまま。

use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

pub fn is_en() -> bool {
    EN.load(Ordering::Relaxed)
}

pub fn set_en(en: bool) {
    EN.store(en, Ordering::Relaxed);
}

/// 日本語 / 英語のどちらかを返す
pub fn pick(ja: &'static str, en: &'static str) -> &'static str {
    if is_en() {
        en
    } else {
        ja
    }
}

/// `--lang en|ja` / `--lang=en` を読んで args から取り除く
fn is_en_value(v: &str) -> bool {
    v.to_ascii_lowercase().starts_with("en")
}

pub fn init(args: &mut Vec<String>) {
    let mut lang = std::env::var("LOILONOTE_LANG").ok();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--lang" && i + 1 < args.len() {
            lang = Some(args[i + 1].clone());
            args.drain(i..=i + 1);
            continue;
        }
        if let Some(v) = args[i].strip_prefix("--lang=") {
            lang = Some(v.to_string());
            args.remove(i);
            continue;
        }
        i += 1;
    }
    if let Some(l) = lang {
        set_en(is_en_value(&l));
    }
}

/// 日本語 / 英語で出力する
#[macro_export]
macro_rules! say {
    ($ja:literal, $en:literal $(, $arg:expr)* $(,)?) => {{
        if $crate::i18n::is_en() {
            println!($en $(, $arg)*)
        } else {
            println!($ja $(, $arg)*)
        }
    }};
}

/// 日本語 / 英語でエラーを返す
#[macro_export]
macro_rules! fail {
    ($ja:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        return Err(anyhow::anyhow!(if $crate::i18n::is_en() {
            format!($en $(, $arg)*)
        } else {
            format!($ja $(, $arg)*)
        }))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lang_values() {
        assert!(is_en_value("en"));
        assert!(is_en_value("en-US"));
        assert!(!is_en_value("ja"));
        assert!(!is_en_value("ja-JP"));
    }
}
