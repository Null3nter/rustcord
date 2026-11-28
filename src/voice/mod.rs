//! Voice connection orchestration (Phase 3 scaffolding).
//!
//! Full 4-step handshake:
//! 1. Opcode 4 Voice State Update on main Gateway
//! 2. Await VOICE_STATE_UPDATE + VOICE_SERVER_UPDATE
//! 3. Voice Gateway Identify → Ready → UDP discovery → Select Protocol → Session Description
//! 4. DAVE MLS E2EE (opcodes 21–31) + cpal/opus audio pipeline
//!
//! This module currently provides the structure and stubs so the rest of the
//! client compiles and runs. Complete the UDP + DAVE path in a follow-up.

pub mod dave;

use crate::state::AppState;
use parking_lot::RwLock;
use std::sync::Arc;

/// High-level voice connection state machine.
#[derive(Debug, Clone, Default)]
pub enum VoicePhase {
    #[default]
    Idle,
    RequestingServer,
    ConnectingGateway,
    DiscoveringUdp,
    SelectingProtocol,
    SessionReady,
    DaveNegotiating,
    Connected,
    Disconnecting,
}

#[derive(Debug, Default)]
pub struct VoiceConnection {
    pub phase: VoicePhase,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub session_id: Option<String>,
    pub token: Option<String>,
    pub endpoint: Option<String>,
    pub ssrc: Option<u32>,
    pub secret_key: Option<[u8; 32]>,
}

impl VoiceConnection {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Request joining a voice channel (sends Opcode 4 on the main Gateway).
/// The actual Gateway write must be wired from the main gateway task;
/// this helper only updates local intent state.
pub fn request_join(
    state: &Arc<RwLock<AppState>>,
    guild_id: Option<String>,
    channel_id: String,
    self_mute: bool,
    self_deaf: bool,
) {
    let mut s = state.write();
    s.voice_channel_id = Some(channel_id);
    s.self_mute = self_mute;
    s.self_deaf = self_deaf;
    // TODO: push Opcode 4 payload onto a channel that the gateway writer consumes.
    log::info!(
        "Voice join requested (guild={:?}, channel={})",
        guild_id,
        s.voice_channel_id.as_deref().unwrap_or("?")
    );
}

pub fn request_leave(state: &Arc<RwLock<AppState>>) {
    let mut s = state.write();
    s.voice_channel_id = None;
    log::info!("Voice leave requested");
}
