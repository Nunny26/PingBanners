# PingBanners for Discord Phoenix

A Rust port of PingBanners for **Discord Phoenix**, Discord's native Rust desktop and mobile client. Vencord can't run on Phoenix because there's no JavaScript or webpack to patch. This port is a plugin for [Sunbird](https://github.com/sunbird-tools/sunbird), the Phoenix client mod that fills Vencord's role there. It's written in Rust and compiled to a sandboxed WebAssembly component.

> [!WARNING]
> This port has **not been run inside Discord yet**. It builds and packs with Sunbird's own tooling and its logic has unit tests, but it hasn't been tested in a live client. See [Status](#status).

**Prebuilt:** [`out/ping-banners.wasm`](out/ping-banners.wasm) (SHA-256 `4ea32fb86672f335ee854a736aedbadac584b39ec522a068cc9e35f924c56ca4`), packed with Sunbird 0.8.4's `plugin-pack`. Install it from **Settings → Sunbird → Install plugin**.

## What it does

It works the same way as the Vencord version:

- **What a banner shows:** a banner for each DM, `@you` mention, reply ping, `@role` you have, and (optionally) `@everyone`/`@here`. Each banner has the server icon, server name and `#channel` (or DM / Group DM), the author's avatar and display name, and a preview of the message.
- **Badge colours:** Mention/Reply is gold, DM is blurple, `@role` uses the role's own colour (purple when it has none), and `@everyone`/`@here` is red.
- **Mutes:** it follows Discord's mute settings, read from Phoenix's own cache. That covers muted servers, categories, channels and threads (by parent), DMs, `@silent`, and the server's "suppress `@everyone`" and "suppress `@role`" switches.
- **Previews:** mentions, roles, channels, custom emojis and timestamps are shown as names. Attachments, voice messages, stickers, polls, forwards and embeds get placeholders.
- **Safety:** all text is stripped of control and bidi-override characters. Images only load from `cdn.discordapp.com`.

### How it looks on Phoenix

Phoenix has no DOM or CSS. Banners are drawn with Sunbird's UI API, which changes a few things:

| | Vencord | Phoenix (this port) |
| --- | --- | --- |
| Banner stack | Top-right overlay | A floating panel pinned to the top right of Discord's window, titled **Pings**, with each banner as a card in it (Desktop) |
| Jump to message | Left-click the banner | **Jump** button (opens a `discord://` link in the running client) |
| Dismiss | Right-click or `×` | **Dismiss** button. The panel's own close button clears them all |
| Auto-dismiss | Progress bar, pauses on hover | Progress bar counts down. Phoenix gives plugins no hover events, so it can't pause on hover |
| Phones | n/a | Discord's own in-app notification banner, with the author's avatar |

You can also pick **Style → Discord notification** on desktop if you prefer Discord's own banner. That style has no Jump button and uses Discord's own timeout.

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| **Style** | Banner stack | Banner stack (Desktop) or Discord notification (also used automatically on phones). |
| **Duration** | `5` | Seconds each banner stays (1–60). |
| **Max banners** | `4` | Banners stacked at once (1–15). The oldest is dropped first. |
| **Ignore current channel** | on | No banner for the channel you have open. Phoenix doesn't tell plugins whether the window is focused, so this also applies while Discord is in the background. |
| **Respect muted** | on | Follow Discord's mute and suppression settings. |
| **Show DMs** | on | DMs and group DMs. |
| **Show mentions** | on | Direct `@you` mentions and reply pings. |
| **Show role mentions** | on | `@role` mentions of roles you have. |
| **Show @everyone** | off | `@everyone` and `@here`. |
| **Test banner** | — | Shows a sample. Press it again to cycle through Mention, DM, Role and `@here`. |

## Building

Sunbird builds plugins inside its own repository, so build this one there too:

```bash
git clone https://github.com/sunbird-tools/sunbird
cp -r PingBanners/phoenix/ping-banners sunbird/plugins/ping-banners
cd sunbird
# add "ping-banners" to the members list in plugins/Cargo.toml, then:
cargo run --release -p plugin-pack -- plugins/ping-banners --out out/
```

`plugin-pack` needs binaryen's `wasm-opt` on your `PATH` (`npm i -g binaryen` works). The plugins workspace pins its own nightly toolchain with the `wasm32-unknown-unknown` target in `plugins/rust-toolchain.toml`, and `rustup` installs it on first build.

Then, in Discord, go to **Settings → Sunbird → Install plugin**, pick `out/ping-banners.wasm`, and turn **ping-banners** on.

The plugin's only grant is `gateway`, which lets it read `MESSAGE_CREATE` and Phoenix's local cache. It never sends anything to Discord or the web.

### Unit tests

The decision logic (`src/logic.rs`) only uses the standard library, so it can be tested anywhere:

```bash
rustc --edition 2024 --test phoenix/ping-banners/src/logic.rs -o /tmp/logic_tests && /tmp/logic_tests
```

## Status

- Done: a full port of the Vencord plugin's behaviour. 15 unit tests pass for the logic: classification order, mute expiry, markup rendering, previews, sanitizing, URLs and settings clamping.
- Done: the glue type-checks with no warnings against bindings that `wit-bindgen 0.64` generates from Sunbird's `wit/` (the version `sunbird-sdk` uses). Clippy runs clean of errors with the pedantic and nursery lints.
- Done: built and packed with Sunbird 0.8.4's own `#[sunbird_sdk::plugin]` macro and `plugin-pack`. The component imports only the base interfaces plus `gateway` and `stores`.
- **Not done:** running Sunbird's plugin harness and testing in a live Phoenix client. Things to check on first run:
  - the floating panel sits at the top right;
  - **Jump** opens the message;
  - the mute and role lookups match your real cache.
- Phoenix is alpha, and Sunbird's cache layout follows Discord's builds. If a Discord update moves fields, mute and role detection may stop matching until the queries are updated.

## Files

- `ping-banners/src/logic.rs`: pure decision logic and its tests.
- `ping-banners/src/lib.rs`: the Sunbird glue, which handles the gateway subscription, cache queries, settings page, the banner stack and the native fallback.
- `ping-banners/Cargo.toml`: written to drop into Sunbird's `plugins/` workspace.
