//! DAVE (Discord Audio & Video End-to-End Encryption) scaffolding.
//!
//! Discord requires DAVE (MLS-based) on all non-Stage voice channels and DM calls.
//! Relevant Voice Gateway opcodes:
//!   21 Prepare Transition
//!   22 Execute Transition
//!   24 Prepare Epoch
//!   25 External Sender
//!   26 MLS Key Package
//!   27 MLS Proposals
//!   28 MLS Commit / Welcome
//!   29 Announce Commit Transition
//!
//! When fully implemented this module will:
//! - Manage an OpenMLS group / epoch
//! - Produce and consume MLS KeyPackages, Proposals, Commits
//! - Encrypt/decrypt Opus frames with the MLS sender key (AES-128-GCM)
//! - Coordinate transitions with the transport AEAD (aead_aes256_gcm_rtpsize etc.)
//!
//! Dependencies such as `openmls` / libdave FFI can be added to Cargo.toml
//! once the rest of the voice pipeline is live.

use serde_json::Value;

/// Placeholder handler for incoming DAVE opcodes on the Voice Gateway.
pub fn handle_dave_opcode(op: u8, _payload: &Value) {
    match op {
        21 => log::debug!("DAVE Prepare Transition"),
        22 => log::debug!("DAVE Execute Transition"),
        24 => log::debug!("DAVE Prepare Epoch"),
        25 => log::debug!("DAVE External Sender"),
        26 => log::debug!("DAVE MLS Key Package"),
        27 => log::debug!("DAVE MLS Proposals"),
        28 => log::debug!("DAVE MLS Commit/Welcome"),
        29 => log::debug!("DAVE Announce Commit Transition"),
        _ => log::trace!("Unhandled DAVE opcode {op}"),
    }
}

/// Placeholder for encrypting an Opus frame under the current MLS sender key.
pub fn encrypt_frame(_plaintext: &[u8]) -> Vec<u8> {
    // TODO: AES-128-GCM with MLS-derived key + nonce
    Vec::new()
}

/// Placeholder for decrypting an incoming DAVE-protected frame.
pub fn decrypt_frame(_ciphertext: &[u8]) -> Option<Vec<u8>> {
    None
}
