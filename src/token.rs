//! auth_token のキャッシュ（`~/.loilonote/token.json`・600）

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::config::Paths;

/// 20 時間（トークン自体は約 24 時間有効）
const TTL_SECS: u64 = 20 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenCache {
    pub token: String,
    pub expires_at: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn save(paths: &Paths, token: &str) -> Result<()> {
    std::fs::create_dir_all(&paths.home)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&paths.home, std::fs::Permissions::from_mode(0o700));
    }
    let cache = TokenCache {
        token: token.to_string(),
        expires_at: now() + TTL_SECS,
    };
    let file = paths.token_file();
    std::fs::write(&file, serde_json::to_string_pretty(&cache)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load(paths: &Paths) -> Option<String> {
    let raw = std::fs::read_to_string(paths.token_file()).ok()?;
    let cache: TokenCache = serde_json::from_str(&raw).ok()?;
    if cache.expires_at <= now() + 60 {
        return None;
    }
    Some(cache.token)
}

/// キャッシュが無い / 期限切れ / API で弾かれたら取り直す
pub fn get(paths: &Paths, force_refresh: bool) -> Result<String> {
    if !force_refresh {
        if let Some(tk) = load(paths) {
            return Ok(tk);
        }
    }
    crate::auth::refresh(paths)
}

pub fn clear(paths: &Paths) {
    let _ = std::fs::remove_file(paths.token_file());
}
