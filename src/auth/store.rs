//! Persist the Discord user token in the OS keyring when available,
//! with a file fallback under the user config directory.

use keyring::Entry;

const SERVICE: &str = "rustcord";
const USER: &str = "discord_user_token";

fn file_path() -> Option<std::path::PathBuf> {
    let base = dirs::config_dir()?;
    Some(base.join("rustcord").join("session.token"))
}

pub fn save_token(token: &str) -> Result<(), String> {
    if let Ok(entry) = Entry::new(SERVICE, USER) {
        if entry.set_password(token).is_ok() {
            return Ok(());
        }
    }
    let path = file_path().ok_or_else(|| "no config dir".to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, token).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_token() -> Option<String> {
    if let Ok(entry) = Entry::new(SERVICE, USER) {
        if let Ok(pw) = entry.get_password() {
            if !pw.is_empty() {
                return Some(pw);
            }
        }
    }
    let path = file_path()?;
    let data = std::fs::read_to_string(path).ok()?;
    let t = data.trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

pub fn clear_token() {
    if let Ok(entry) = Entry::new(SERVICE, USER) {
        let _ = entry.delete_credential();
    }
    if let Some(path) = file_path() {
        let _ = std::fs::remove_file(path);
    }
}
