//! Authentication: Discord Remote Auth (QR), secure token store.

pub mod remote_auth;
pub mod store;

pub use remote_auth::{run_remote_auth, RemoteAuthEvent, RemoteAuthError};
pub use store::{load_token, save_token, clear_token};
