//! Persist OAuth tokens under the user config directory.

use super::oauth::OAuthTokens;
use std::path::PathBuf;

fn token_path() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    Some(base.join("rustcord").join("oauth_tokens.json"))
}

pub fn save_tokens(tokens: &OAuthTokens) -> std::io::Result<()> {
    let path = token_path().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "no config dir")
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(tokens)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    std::fs::write(path, json)
}

pub fn load_tokens() -> Option<OAuthTokens> {
    let path = token_path()?;
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

pub fn clear_tokens() {
    if let Some(path) = token_path() {
        let _ = std::fs::remove_file(path);
    }
}
