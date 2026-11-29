# Rustcord

Native Discord client in pure Rust (`egui` + `tokio`). No Electron.

## Login

### QR code (recommended)

1. Start Rustcord — you see a login screen.
2. Click **Show QR code**.
3. Open the **Discord mobile app** → scan the code → confirm **Log In**.

Rustcord uses Discord’s official **Remote Auth** protocol. Your password never enters this app; the token is delivered encrypted and stored in the OS keyring (or a locked config file).

### Other options

- **Advanced → Sign in with token** — paste a user token (power users).
- Environment variable `DISCORD_TOKEN` — still works for automation.

### Logout

Clear the saved session (keyring / config) and restart, or delete `~/.config/rustcord/session.token`.

## Features

- Official-style QR login (Remote Auth v2)
- Split-focus chat panes, image viewer, sticky notes, pinable member list
- Gateway v10 + zlib-stream, REST v10
- Voice (scaffolding; full DAVE E2EE + audio pipeline in progress)

## Build

```bash
cargo run --release
```

GitHub Actions produces Windows / Linux / macOS binaries on version tags (`v*`) or via manual workflow dispatch.

## Disclaimer

Unofficial client. Use at your own risk; respect Discord’s Terms of Service.

## License

MIT
