# PingBanners

A [Vencord](https://github.com/Vendicated/Vencord) userplugin that pops up notification banners in the top-right corner of Discord when you get pinged or DMed, so you can actually tell which server and channel it came from without looking through your server list.

> [!TIP]
> **Using Discord Phoenix (the new native Rust client)?** Vencord doesn't run there. A Rust port of PingBanners for the [Sunbird](https://github.com/sunbird-tools/sunbird) client mod lives in [`phoenix/`](phoenix/).

## Features

- Shows the server icon, server name, `#channel` (or DM / Group DM), author avatar, display name, and a 2-line message preview.
- **Controls:** Left-click to jump straight to the message, right-click or click `×` to dismiss, and hover to pause the auto-dismiss timer.
- **Color-coded left border:**
  - `@user` / reply: Gold
  - DM / Group DM: Blurple
  - `@role`: Your matched role color (falls back to purple)
  - `@everyone` / `@here`: Red
- Respects Discord's native mute settings (muted servers, categories, channels, threads, DMs, `@silent`, and `@everyone` / `@role` suppressions).
- Uses Discord's CSS variables so it matches Dark, Light, Ash, Onyx, and custom themes.
- Includes a **Test Banner** button in the plugin settings.

## Installation

> [!NOTE]
> Custom userplugins require a local Vencord build rather than the standard pre-compiled installer.

### From Releases
1. Download `PingBanners.zip` from [**Releases**](../../releases).
2. Extract the `pingBanners` folder into Vencord's `src/userplugins/` (or `src/plugins/`) directory.
3. Run `pnpm build`, reload Discord (`Ctrl+R`), and enable **PingBanners** in **User Settings -> Vencord -> Plugins**.

### From Source
1. Clone this repo into `src/userplugins/pingBanners` (or `src/plugins/pingBanners`):
   ```bash
   git clone https://github.com/Nunny26/PingBanners src/userplugins/pingBanners
   ```
2. Build Vencord (`--dev` isn't required) and reload Discord (`Ctrl+R`):
   ```bash
   pnpm build
   ```
3. Enable **PingBanners** in **User Settings -> Vencord -> Plugins**.

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| **Duration** | `5s` | Auto-dismiss time in seconds (pauses on hover). |
| **Max Banners** | `4` | Max banners stacked at once (drops the oldest first). |
| **Ignore Current Channel** | `true` | Don't show banners for the channel you're currently looking at. |
| **Respect Muted** | `true` | Follow Discord's mute and suppression settings. |
| **Show DMs** | `true` | Show banners for DMs and Group DMs. |
| **Show Mentions** | `true` | Show banners for direct `@user` mentions and replies. |
| **Show Role Mentions** | `true` | Show banners for `@role` mentions that apply to you. |
| **Show Everyone** | `false` | Show banners for `@everyone` and `@here`. |

## Security

- **Renderer-only:** No Node.js, Electron, shell, filesystem, or `native.ts` IPC calls. Only exports the default `definePlugin` definition.
- **Input handling:** Incoming Flux/gateway fields are treated as untrusted. Snowflakes, routes, and hex colors are validated, control/bidi characters are stripped, text renders via React text nodes (no `innerHTML`), and image URLs are locked to `https://cdn.discordapp.com`, `https://media.discordapp.net`, and local `/assets/` paths with `referrerPolicy="no-referrer"`.

## License

[GPL-3.0-or-later](./LICENSE), matching Vencord's license.
