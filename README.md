# Rustcord

Lightweight native Discord client in pure Rust (egui + tokio). **No Electron.**

## Login (official OAuth2)

Rustcord uses **Discord OAuth2 with PKCE**. You log in on **discord.com** in your browser.
The app never sees your password — only a scoped access token Discord issues for this application.

### One-time setup

1. Open [Discord Developer Portal](https://discord.com/developers/applications) → **New Application**
2. **OAuth2 → General** → copy **Client ID**
3. **OAuth2 → Redirects** → add exactly: `http://127.0.0.1:3847/callback`
4. Enable **Public Client** (so no client secret is required in the app)
5. Run Rustcord and paste the Client ID on the login screen  
   (or set `DISCORD_CLIENT_ID` in the environment)

### Run

```bash
export DISCORD_CLIENT_ID="your_application_client_id"
cargo run --release
```

Click **Log in with Discord** → browser opens → approve → return to the app.

Tokens are stored under your OS config dir (`~/.config/rustcord/oauth_tokens.json` on Linux).

### Important limits

OAuth tokens are **scoped application tokens**. They are not the same as the full user token the official desktop client uses. Gateway features that require a full user session may be limited; REST calls work for the scopes you requested (`identify`, `guilds` by default).

## Features

- Official browser OAuth login (PKCE)
- Split-focus chat panes, image viewer, sticky notes, pinable member list
- Gateway v10 + zlib-stream (best-effort with OAuth)
- REST v10 with realistic client headers

## Build artifacts

GitHub Actions builds Windows / Linux / macOS binaries on push to `main`.

## License

MIT
