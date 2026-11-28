# Rustcord

Lightweight, native desktop Discord client written in pure Rust.

No Electron. No webviews. Built with `egui` + `eframe` (wgpu), `tokio`, `reqwest`, and `tokio-tungstenite`.

## Features

- Auth via `DISCORD_TOKEN` (user token)
- Gateway v10 with zlib-stream, Identify/Resume, heartbeats
- REST v10 messages, optimistic send
- **3-column UI** + toolbar
- **Split focus** — 1–4 chat panes side-by-side (toolbar or right-click channel → Open in new pane)
- **Image viewer** — click image attachments to open tiled viewer with decode (PNG/JPEG/GIF/WebP)
- **Member list** — pin members to top, mark friends, friends-on-top toggle, local nicknames
- **Sticky notes** — floating colored notes pinned on the client
- Voice / DAVE scaffolding (optional feature)

## Run

```bash
export DISCORD_TOKEN="your_user_token"
cargo run --release
```

Optional voice deps: `cargo run --release --features voice`

## Windows / multi-platform binaries

GitHub Actions (`.github/workflows/build.yml`) builds release artifacts on every push to `main`:

- `rustcord-windows-x86_64.exe`
- `rustcord-linux-x86_64`
- `rustcord-macos-x86_64` / `rustcord-macos-aarch64`

Download from the Actions run **Artifacts** section, or from a GitHub Release when a `v*` tag is pushed.

## Disclaimer

Unofficial client. Using a user token outside the official Discord client may violate Discord's Terms of Service. Personal/educational use only.

## License

MIT
