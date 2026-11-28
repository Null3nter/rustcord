//! Official Discord OAuth2 (authorization code + PKCE).

pub mod oauth;
mod store;

pub use oauth::{start_oauth_login, OAuthTokens, OAuthError};
pub use store::{load_tokens, save_tokens, clear_tokens};
