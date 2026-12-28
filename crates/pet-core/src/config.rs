use crate::model::RoleId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleConfig {
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(default)]
    pub orca_bot_names: Vec<String>,
}

impl RoleConfig {
    pub fn default_for(role: RoleId) -> Self {
        Self {
            visible: !matches!(role, RoleId::Claude),
            x: None,
            y: None,
            orca_bot_names: role.default_orca_bot_names(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_hook_port")]
    pub hook_port: u16,
    #[serde(default = "default_pet_size")]
    pub pet_size: u32,
    #[serde(default = "default_poll_interval_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_true")]
    pub enable_orca: bool,
    #[serde(default = "default_true")]
    pub enable_codex: bool,
    #[serde(default = "default_true")]
    pub enable_dsh: bool,
    #[serde(default = "default_true")]
    pub enable_hooks: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orca_cli_override: Option<String>,
    #[serde(default)]
    pub roles: BTreeMap<String, RoleConfig>,
}

fn default_hook_port() -> u16 {
    17420
}
fn default_pet_size() -> u32 {
    160
}
fn default_poll_interval_ms() -> u64 {
    2000
}
fn default_true() -> bool {
    true
}
fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut roles = BTreeMap::new();
        for role in RoleId::ALL {
            roles.insert(role.key().to_string(), RoleConfig::default_for(role));
        }
        Self {
            hook_port: default_hook_port(),
            pet_size: default_pet_size(),
            poll_interval_ms: default_poll_interval_ms(),
            enable_orca: true,
            enable_codex: true,
            enable_dsh: true,
            enable_hooks: true,
            all_hidden: false,
            orca_cli_override: None,
            roles,
        }
    }
}

impl AppConfig {
    pub fn role_config(&self, role: RoleId) -> RoleConfig {
        self.roles
            .get(role.key())
            .cloned()
            .unwrap_or_else(|| RoleConfig::default_for(role))
    }

    pub fn role_config_mut(&mut self, role: RoleId) -> &mut RoleConfig {
        self.roles
            .entry(role.key().to_string())
            .or_insert_with(|| RoleConfig::default_for(role))
    }

    /// Pure portable config: always resolves `config.user.toml` beside the running exe
    /// (or the repo root during `cargo run`), never touching `%APPDATA%`.
    pub fn resolve_path(_fallback_dir: &Path) -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let user_cfg = dir.join("config.user.toml");
                if user_cfg.exists()
                    || dir.join("config.default.toml").exists()
                    || dir.join("assets").join("characters").exists()
                {
                    return user_cfg;
                }
                for ancestor in dir.ancestors().take(4) {
                    if ancestor.join("Cargo.toml").exists()
                        && ancestor.join("assets").join("characters").exists()
                    {
                        return ancestor.join("config.user.toml");
                    }
                }
                return user_cfg;
            }
        }
        PathBuf::from("config.user.toml")
    }

    /// Copies `config.default.toml` to `path` on first launch if `path` does not exist yet.
    pub fn ensure_user_config(path: &Path) {
        if path.exists() {
            return;
        }
        let default_path = path.with_file_name("config.default.toml");
        if default_path.exists() {
            let _ = fs::copy(&default_path, path);
        } else {
            let _ = Self::default().save(path);
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        let raw = fs::read_to_string(path)
            .or_else(|_| fs::read_to_string(path.with_file_name("config.default.toml")));
        let Ok(raw) = raw else {
            return Self::default();
        };
        let mut cfg: AppConfig = toml::from_str(&raw).unwrap_or_default();
        for role in RoleId::ALL {
            let entry = cfg
                .roles
                .entry(role.key().to_string())
                .or_insert_with(|| RoleConfig::default_for(role));
            if entry.orca_bot_names.is_empty() {
                entry.orca_bot_names = role.default_orca_bot_names();
            }
        }
        cfg.pet_size = cfg.pet_size.clamp(64, 300);
        cfg.poll_interval_ms = cfg.poll_interval_ms.clamp(500, 30_000);
        cfg
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| format!("serialize config: {e}"))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, body).map_err(|e| format!("write temp config failed: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("replace config failed: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_hidden_round_trip() {
        let cfg = AppConfig::default();
        assert!(!cfg.all_hidden);
        let s = toml::to_string_pretty(&cfg).unwrap();
        assert!(!s.contains("all_hidden"));

        let mut hidden = cfg;
        hidden.all_hidden = true;
        let s2 = toml::to_string_pretty(&hidden).unwrap();
        assert!(s2.contains("all_hidden = true"));
        let decoded: AppConfig = toml::from_str(&s2).unwrap();
        assert!(decoded.all_hidden);
    }

    #[test]
    fn ensure_user_config_copies_default_without_overwriting_existing() {
        let dir = tempfile::tempdir().unwrap();
        let default_path = dir.path().join("config.default.toml");
        let user_path = dir.path().join("config.user.toml");
        fs::write(&default_path, "pet_size = 180\n").unwrap();

        AppConfig::ensure_user_config(&user_path);
        assert_eq!(fs::read_to_string(&user_path).unwrap(), "pet_size = 180\n");

        fs::write(&user_path, "pet_size = 200\n").unwrap();
        AppConfig::ensure_user_config(&user_path);
        assert_eq!(fs::read_to_string(&user_path).unwrap(), "pet_size = 200\n");
    }
}
