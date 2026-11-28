# Rustcord

Lightweight, native desktop Discord client written in pure Rust.

No Electron. No webviews. Built with `egui` + `eframe` (wgpu), `tokio`, `reqwest`, and `tokio-tungstenite`.

## Features (current)

- **Authentication** via `DISCORD_TOKEN` environment variable (user token, no `Bot ` prefix)
- Realistic browser-mimicking REST headers (`User-Agent`, `X-Super-Properties`, locale)
- Main Gateway (`wss://gateway.discord.gg/?v=10&encoding=json&compress=zlib-stream`)
  - Stateful `zlib-stream` decompression with a single persistent `flate2::Decompress`
  - Heartbeating with jitter, Identify, Resume, Reconnect, Invalid Session handling
- `READY` event hydration of DMs / Group DMs and Guilds
- Message history via REST (`GET /channels/{id}/messages`) with pagination support
- Live `MESSAGE_CREATE` / `MESSAGE_UPDATE` / `MESSAGE_DELETE` / `TYPING_START`
- Optimistic message sending with nonce
- 3-column Discord-like UI (server rail, channel/DM sidebar, main chat + user bar)

## Voice / DAVE (scaffolded)

Full 4-step voice handshake + DAVE MLS E2EE opcodes and audio pipeline are structured in `src/voice/` and will be completed next. Discord now requires DAVE on non-Stage voice channels and DMs.

## Building

```bash
export DISCORD_TOKEN="your_user_token"
cargo run --release
```

### Cross-platform release builds (GitHub Actions)

The workflow in `.github/workflows/build.yml` builds release binaries for:

- Linux (x86_64-unknown-linux-gnu)
- Windows (x86_64-pc-windows-msvc)
- macOS (x86_64-apple-darwin and aarch64-apple-darwin)

Artifacts are uploaded on every push to `main` and on tags.

## Architecture

```
src/
  main.rs          # eframe entry + tokio runtime bridge
  state.rs         # Shared AppState (Arc<RwLock>)
  api/
    rest.rs        # Discord REST API v10 client
    gateway.rs     # Main Gateway WebSocket + zlib-stream + state machine
  voice/
    mod.rs         # Voice connection orchestration
    dave.rs        # DAVE / MLS opcodes & frame crypto scaffolding
  ui/
    mod.rs         # egui layout (3-column Discord UI)
```

## Disclaimer

This is an unofficial client. Using a user token outside the official Discord client may violate Discord's Terms of Service. Use at your own risk and only for personal/educational purposes.

## License

MIT
