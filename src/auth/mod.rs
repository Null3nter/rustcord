//! Authentication: Discord Remote Auth (QR), secure token store.

pub mod remote_auth;
pub mod store;

pub use remote_auth::RemoteAuthEvent;
pub use store::{clear_token, load_token, save_token};
