//! 保存場所と定数

use std::path::PathBuf;

use anyhow::{anyhow, Result};

pub const API: &str = "https://n.loilo.tv";
pub const APP_URL: &str = "https://loilonote.app/_/";
pub const LOGIN_URL: &str = "https://loilonote.app/login";

/// `~/.loilonote`（LOILONOTE_HOME で上書き）
pub struct Paths {
    pub home: PathBuf,
}

impl Paths {
    pub fn locate() -> Result<Self> {
        if let Ok(h) = std::env::var("LOILONOTE_HOME") {
            return Ok(Self {
                home: PathBuf::from(h),
            });
        }
        let home = std::env::var("HOME")
            .map_err(|_| anyhow!(crate::i18n::pick("HOME が未設定です", "HOME is not set")))?;
        Ok(Self {
            home: PathBuf::from(home).join(".loilonote"),
        })
    }

    pub fn profile(&self) -> PathBuf {
        match std::env::var("LOILONOTE_PROFILE") {
            Ok(p) if !p.is_empty() => PathBuf::from(p),
            _ => self.home.join("profile"),
        }
    }

    pub fn token_file(&self) -> PathBuf {
        self.home.join("token.json")
    }

    pub fn backups(&self) -> PathBuf {
        self.home.join("backups")
    }

    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(self.profile())?;
        std::fs::create_dir_all(self.backups())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [&self.home, &self.backups()] {
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
        Ok(())
    }
}
