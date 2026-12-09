//! Settings and the Spotify token, stored under the user's config directory.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Default redirect URI the app registers in Spotify.
pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";

/// Settings that survive across runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub client_id: String,
    #[serde(default = "default_redirect")]
    pub redirect_uri: String,
}

fn default_redirect() -> String {
    DEFAULT_REDIRECT_URI.to_string()
}

impl Config {
    pub fn with_defaults() -> Self {
        Self {
            client_id: String::new(),
            redirect_uri: default_redirect(),
        }
    }
}

/// A stored Spotify OAuth token.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Token {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// Unix seconds.
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub scope: String,
}

/// The directory holding `config.json` and `token.json`.
pub fn dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("STL_CONFIG_DIR") {
        if !d.is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    base_config_dir().map(|base| base.join("spotify-terminal-lyrics"))
}

fn base_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
            if !x.is_empty() {
                return Some(PathBuf::from(x));
            }
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
    }
}

/// Path of a file in the config directory.
pub fn path(name: &str) -> Option<PathBuf> {
    dir().map(|d| d.join(name))
}

pub fn display_dir() -> String {
    dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "<config directory>".to_string())
}

/// Reads `config.json`, falling back to defaults.
pub fn load() -> Config {
    let Some(p) = path("config.json") else {
        return Config::with_defaults();
    };
    let Ok(data) = fs::read_to_string(p) else {
        return Config::with_defaults();
    };
    let mut cfg: Config = match serde_json::from_str(&data) {
        Ok(c) => c,
        Err(_) => return Config::with_defaults(),
    };
    if cfg.redirect_uri.is_empty() {
        cfg.redirect_uri = default_redirect();
    }
    cfg
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let Some(p) = path("config.json") else {
        return Err("could not locate config directory".into());
    };
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("could not create config dir: {e}"))?;
    }
    let data = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&p, data + "\n").map_err(|e| format!("could not write config: {e}"))
}

pub fn load_token() -> Result<Token, String> {
    let Some(p) = path("token.json") else {
        return Err("could not locate config directory".into());
    };
    let data = fs::read_to_string(&p).map_err(|_| "not logged in; run `stl login` first".to_string())?;
    let token: Token =
        serde_json::from_str(&data).map_err(|e| format!("corrupt token file: {e}"))?;
    if token.access_token.is_empty() {
        return Err("token file has no access token".into());
    }
    Ok(token)
}

pub fn save_token(token: &Token) -> Result<(), String> {
    let Some(p) = path("token.json") else {
        return Err("could not locate config directory".into());
    };
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("could not create config dir: {e}"))?;
    }
    let data = serde_json::to_string_pretty(token).map_err(|e| e.to_string())?;
    fs::write(&p, data + "\n").map_err(|e| format!("could not write token: {e}"))
}

/// Removes `token.json` when present.
pub fn clear_token() -> Result<(), String> {
    let Some(p) = path("token.json") else {
        return Ok(());
    };
    match fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not remove token: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stl-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_config_and_token() {
        let dir = temp_dir("config");
        std::env::set_var("STL_CONFIG_DIR", &dir);

        let mut cfg = Config::with_defaults();
        cfg.client_id = "abc123".into();
        save(&cfg).unwrap();
        assert_eq!(load().client_id, "abc123");

        let token = Token {
            access_token: "at".into(),
            refresh_token: "rt".into(),
            expires_at: 1234,
            scope: "s".into(),
        };
        save_token(&token).unwrap();
        assert_eq!(load_token().unwrap().refresh_token, "rt");

        clear_token().unwrap();
        assert!(load_token().is_err());

        std::env::remove_var("STL_CONFIG_DIR");
        let _ = fs::remove_dir_all(dir);
    }
}
