# PingBanners

Lightweight, non-intrusive top-right notification banners for [Vencord](https://github.com/Vendicated/Vencord) whenever you receive a DM, `@user` mention, reply ping, `@role` mention, or `@everyone` / `@here` ping—complete with server/channel context and instant click-to-jump navigation.

## Features

- **Clear Context at a Glance:** Displays the server icon (or acronym badge), server name, `#channel-name` (or Direct Message / Group DM), author avatar, display name, and a 2-line formatted message preview.
- **Color-Coded Ping Accents:**
  - **Direct `@user` / Reply Ping:** Gold
  - **Direct Message / Group DM:** Blurple
  - **Role Mention:** Your matched Discord role color (with purple fallback)
  - **`@everyone` / `@here`:** Red
- **Interactive Controls:**
  - **Left-click:** Jumps straight to the channel and message, then dismisses.
  - **Right-click or `×` button:** Dismisses immediately.
  - **Hover:** Pauses the auto-dismiss timer and progress bar until you move your cursor away.
- **Native Discord Mute & Theme Integration:**
  - Respects muted servers, categories, channels, threads, DMs, `@silent` messages, and server-level `@everyone` / `@role` suppressions.
  - Matches Discord's native theme CSS variables across Dark, Light, Ash, Onyx, and custom themes.
- **Built-in Preview:** Includes a **Test Banner** button right inside the plugin settings modal.

## Installation

### From Releases
1. Download `PingBanners.zip` from the [**Releases**](../../releases) page.
2. Extract the `pingBanners` folder into Vencord's `src/userplugins/` (or `src/plugins/`) directory.
3. Run `pnpm build`, reload Discord (`Ctrl+R`), and enable **PingBanners** in **User Settings -> Vencord -> Plugins**.

### From Source
1. Clone or copy this repository (`index.tsx` and `styles.css`) into `src/plugins/pingBanners` (or `src/userplugins/pingBanners`):
   ```bash
   git clone https://github.com/<your-username>/PingBanners src/userplugins/pingBanners
   ```
2. Build Vencord (`--dev` is not required) and reload Discord (`Ctrl+R`):
   ```bash
   pnpm build
   ```
3. Enable **PingBanners** in **User Settings -> Vencord -> Plugins**.

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| **Duration** | `5s` | Auto-dismiss timer in seconds (pauses while hovered). |
| **Max Banners** | `4` | Maximum stacked banners shown at once (oldest dropped first). |
| **Ignore Current Channel** | `true` | Suppresses banners when you are actively viewing that channel. |
| **Respect Muted** | `true` | Honors Discord's muted servers, channels, threads, and suppressions. |
| **Show DMs** | `true` | Show banners for Direct Messages and Group DMs. |
| **Show Mentions** | `true` | Show banners for direct `@user` mentions and reply pings. |
| **Show Role Mentions** | `true` | Show banners for `@role` mentions applying to your roles. |
| **Show Everyone** | `false` | Show banners for `@everyone` and `@here` pings. |

## Security Notes

- **Renderer-only:** Uses zero Node.js, Electron, shell, filesystem, or native IPC (`native.ts`) APIs, and exports only the `definePlugin` default definition.
- **Strict Input Sanitization:** Treats all incoming Flux/gateway fields as untrusted—snowflakes, route paths, and hex colors are strictly validated, control/bidirectional override characters are stripped, all text is rendered via React text nodes (never `innerHTML`), and image `src` URLs are restricted strictly to `https://cdn.discordapp.com`, `https://media.discordapp.net`, and local `/assets/` paths (`referrerPolicy="no-referrer"`).

## License

Licensed under [GPL-3.0-or-later](./LICENSE), matching Vencord's upstream license requirements.
