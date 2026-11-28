# Rustcord

Lightweight, native desktop Discord client written in pure Rust.

No Electron. No webviews. Built with `egui` + `eframe` (`wgpu`), `tokio`, `reqwest`, and `tokio-tungstenite`.

## Features

- **Native Performance** — Pure Rust UI rendered via `wgpu` with minimal memory and CPU overhead
- **Gateway v10** — Full WebSocket lifecycle with `zlib-stream` decompression, `Identify`/`Resume`, and automatic heartbeats
- **REST v10 Messaging** — Fast message history loading and optimistic message sending
- **3-Column Layout + Toolbar** — Clean server rail, channel list, chat area, and member sidebar
- **Split Focus** — Open 1–4 chat panes side-by-side (via the toolbar or right-clicking any channel → *Open in new pane*)
- **Tiled Image Viewer** — Click image attachments to open a multi-image tiled viewer with native decoding (`PNG`, `JPEG`, `GIF`, `WebP`)
- **Custom Member List** — Pin important members to the top, mark friends, toggle *Friends on Top*, and assign private local nicknames
- **Sticky Notes** — Floating, color-coded notes pinned directly inside your client workspace
- **Voice / DAVE Scaffolding** — Optional compile-time feature flag for voice support

---

## Getting Your Discord Token

Rustcord authenticates directly as your Discord account using your personal session token. 

> **Security Warning:** Your Discord token grants full access to your account (bypassing 2FA). **Never** share it, paste it into untrusted websites, or commit it to Git. Only use your own token on a machine you control.

### Method 1: Via Browser DevTools (Recommended)

1. Open [discord.com/app](https://discord.com/app) in a desktop browser (Chrome, Edge, Brave, or Firefox) and log into your account.
2. Open **Developer Tools**:
   - **Windows / Linux:** Press `Ctrl + Shift + I` (or `F12`)
   - **macOS:** Press `Cmd + Option + I`
3. Go to the **Network** tab at the top of Developer Tools.
4. In the Network filter box, type `/api` (or `science` / `messages`).
5. Click on any server or channel in Discord to trigger a network request.
6. Click one of the requests in the list (for example, `messages?limit=50`), open its **Headers** sub-tab, and scroll down to **Request Headers**.
7. Find the **`authorization`** header and copy its value—that string is your token.

### Method 2: Via the Desktop Discord App

1. Open the official Discord desktop client.
2. Press `Ctrl + Shift + I` (Windows/Linux) or `Cmd + Option + I` (macOS) to open DevTools *(if disabled on Stable, temporarily set `"DANGEROUS_ENABLE_DEVTOOLS_ONLY_ENABLE_IF_YOU_KNOW_WHAT_YOU_ARE_DOING": true` in your Discord `settings.json`)*.
3. Follow steps **3–7** from Method 1 above.

---

## Running Rustcord

Set your token as an environment variable in your terminal session and launch the release build.

### Linux / macOS (`bash` / `zsh`)

```bash
export DISCORD_TOKEN="your_token_here"
cargo run --release