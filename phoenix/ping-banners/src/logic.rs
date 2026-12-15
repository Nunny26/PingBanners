// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 Nunny

//! Everything `PingBanners` decides without asking the host: which pings make a
//! banner, how a message is previewed, and which URLs and links it may use.
//! Std only, so `rustc --test src/logic.rs` runs these tests on any machine.

/// Message types that are ordinary chat: default, reply, slash command, context
/// menu command and auto-moderation alert.
pub const CHAT_MESSAGE_TYPES: [u32; 5] = [0, 19, 20, 21, 23];
/// `SUPPRESS_NOTIFICATIONS`, set on `@silent` messages.
pub const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;
/// `IS_VOICE_MESSAGE` on an attachment.
pub const VOICE_MESSAGE: u64 = 1 << 13;
/// The reply message type.
pub const REPLY: u32 = 19;
/// Channel type of a group DM.
pub const GROUP_DM: u32 = 3;
/// Relationship type of a blocked user.
pub const BLOCKED: u32 = 2;

pub const MAX_LABEL_CHARS: usize = 80;
pub const MAX_PREVIEW_CHARS: usize = 320;
const MAX_CONTENT_CHARS: usize = 2000;

pub const GOLD: u32 = 0x00F0_B232;
pub const BLURPLE: u32 = 0x0058_65F2;
pub const PURPLE: u32 = 0x009B_59B6;
pub const RED: u32 = 0x00F2_3F43;

const CDN: &str = "https://cdn.discordapp.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
   Dm,
   Mention,
   Role,
   Everyone,
}

impl Kind {
   /// The accent the Vencord version drew as the banner's left border.
   #[must_use]
   pub const fn accent(self) -> u32 {
      match self {
         Self::Dm => BLURPLE,
         Self::Mention => GOLD,
         Self::Role => PURPLE,
         Self::Everyone => RED,
      }
   }
}

/// What one banner shows, already sanitized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
   pub kind:            Kind,
   pub badge:           String,
   pub accent:          u32,
   pub source_icon:     Option<String>,
   pub source_fallback: String,
   pub source_title:    String,
   pub channel_label:   Option<String>,
   pub author:          String,
   pub avatar:          String,
   pub preview:         String,
   /// The preview is only a placeholder like `[Attachment]`.
   pub placeholder:     bool,
   pub jump:            Option<String>,
}

impl Banner {
   /// "Server • #channel", or just the DM's name.
   #[must_use]
   pub fn location(&self) -> String {
      self.channel_label.as_ref().map_or_else(
         || self.source_title.clone(),
         |channel| format!("{} • {channel}", self.source_title),
      )
   }

   /// Title and body for Discord's own notification banner.
   #[must_use]
   pub fn native(&self) -> (String, String) {
      (
         sanitize(&format!("{} • {}", self.author, self.location()), 120),
         sanitize(&format!("{}: {}", self.badge, self.preview), MAX_PREVIEW_CHARS),
      )
   }
}

const fn unsafe_char(c: char) -> bool {
   c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Drops control and bidi override characters, folds runs of whitespace into
/// one space, and cuts to `max` characters with an ellipsis.
#[must_use]
pub fn sanitize(text: &str, max: usize) -> String {
   let mut out = String::with_capacity(text.len().min(max * 4));
   let mut space = false;
   for c in text.chars() {
      if unsafe_char(c) || c.is_whitespace() {
         space = true;
         continue;
      }
      if space && !out.is_empty() {
         out.push(' ');
      }
      space = false;
      out.push(c);
   }
   if max == 0 {
      return String::new();
   }
   if out.chars().count() <= max {
      return out;
   }
   let mut cut = out.chars().take(max - 1).collect::<String>();
   cut.truncate(cut.trim_end().len());
   cut.push('…');
   cut
}

/// Up to two initials, for a server or group DM without an icon.
#[must_use]
pub fn acronym(name: &str) -> String {
   let initials = sanitize(name, MAX_LABEL_CHARS)
      .split(' ')
      .filter_map(|word| word.chars().next())
      .take(2)
      .flat_map(char::to_uppercase)
      .collect::<String>();
   if initials.is_empty() {
      "?".to_owned()
   } else {
      initials
   }
}

/// An avatar, icon or banner hash Discord could have made.
#[must_use]
pub fn is_image_hash(hash: &str) -> bool {
   let hex = hash.strip_prefix("a_").unwrap_or(hash);
   (16..=64).contains(&hex.len()) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The avatar `user` shows in `guild`: their server avatar, else their own,
/// else Discord's default for them.
#[must_use]
pub fn avatar_url(
   user: u64,
   guild: Option<u64>,
   member_avatar: Option<&str>,
   avatar: Option<&str>,
   discriminator: Option<&str>,
) -> String {
   if let (Some(guild), Some(hash)) = (guild, member_avatar.filter(|hash| is_image_hash(hash))) {
      return format!("{CDN}/guilds/{guild}/users/{user}/avatars/{hash}.png?size=64");
   }
   if let Some(hash) = avatar.filter(|hash| is_image_hash(hash)) {
      return format!("{CDN}/avatars/{user}/{hash}.png?size=64");
   }
   default_avatar_url(user, discriminator)
}

/// Discord's default avatar: by discriminator for legacy usernames, by id for
/// everyone else.
#[must_use]
pub fn default_avatar_url(user: u64, discriminator: Option<&str>) -> String {
   let index = match discriminator.and_then(|tag| tag.parse::<u64>().ok()) {
      Some(tag) if tag > 0 => tag % 5,
      _ => (user >> 22) % 6,
   };
   format!("{CDN}/embed/avatars/{index}.png")
}

#[must_use]
pub fn guild_icon_url(guild: u64, hash: &str) -> Option<String> {
   is_image_hash(hash).then(|| format!("{CDN}/icons/{guild}/{hash}.png?size=64"))
}

#[must_use]
pub fn group_icon_url(channel: u64, hash: &str) -> Option<String> {
   is_image_hash(hash).then(|| format!("{CDN}/channel-icons/{channel}/{hash}.png?size=64"))
}

/// A `discord://` link that opens the message in the running client.
#[must_use]
pub fn jump_link(guild: Option<u64>, channel: u64, message: Option<u64>) -> String {
   let guild = guild.map_or_else(|| "@me".to_owned(), |guild| guild.to_string());
   let base = format!("discord://-/channels/{guild}/{channel}");
   message.map_or_else(|| base.clone(), |message| format!("{base}/{message}"))
}

/// One piece of message markup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece<'text> {
   Text(&'text str),
   User(u64),
   Role(u64),
   Channel(u64),
   Emoji(&'text str),
   Time(i64),
}

fn digits(text: &str, min: usize, max: usize) -> Option<(&str, &str)> {
   let end = text
      .bytes()
      .position(|byte| !byte.is_ascii_digit())
      .unwrap_or(text.len());
   (min..=max)
      .contains(&end)
      .then(|| text.split_at(end))
}

fn snowflake(text: &str) -> Option<(u64, &str)> {
   let (id, rest) = digits(text, 15, 22)?;
   Some((id.parse().ok()?, rest))
}

/// The markup token at the start of `text`, which starts with `<`, and its
/// length in bytes.
fn token(text: &str) -> Option<(Piece<'_>, usize)> {
   let body = text.strip_prefix('<')?;
   let close = body.find('>')?;
   let inner = &body[..close];
   let len = close + 2;
   let piece = if let Some(rest) = inner.strip_prefix("@&") {
      let (id, tail) = snowflake(rest)?;
      tail.is_empty().then_some(Piece::Role(id))?
   } else if let Some(rest) = inner.strip_prefix('@') {
      let (id, tail) = snowflake(rest.strip_prefix('!').unwrap_or(rest))?;
      tail.is_empty().then_some(Piece::User(id))?
   } else if let Some(rest) = inner.strip_prefix('#') {
      let (id, tail) = snowflake(rest)?;
      tail.is_empty().then_some(Piece::Channel(id))?
   } else if let Some(rest) = inner.strip_prefix("t:") {
      let (seconds, tail) = digits(rest, 1, 12)?;
      let styled = tail.is_empty()
         || tail.len() == 2 && tail.starts_with(':') && "tTdDfFR".contains(&tail[1..]);
      styled.then_some(Piece::Time(seconds.parse().ok()?))?
   } else {
      let rest = inner.strip_prefix('a').unwrap_or(inner).strip_prefix(':')?;
      let (name, id) = rest.split_once(':')?;
      let named = (1..=64).contains(&name.len())
         && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'~');
      (named && snowflake(id).is_some_and(|(_, tail)| tail.is_empty())).then_some(Piece::Emoji(name))?
   };
   Some((piece, len))
}

/// Splits message content into text and the markup Discord draws as names.
#[must_use]
pub fn parse_markup(content: &str) -> Vec<Piece<'_>> {
   let content = match content.char_indices().nth(MAX_CONTENT_CHARS) {
      Some((at, _)) => &content[..at],
      None => content,
   };
   let mut pieces = Vec::new();
   let mut plain = 0;
   let mut at = 0;
   while let Some(found) = content[at..].find('<') {
      let start = at + found;
      if let Some((piece, len)) = token(&content[start..]) {
         if plain < start {
            pieces.push(Piece::Text(&content[plain..start]));
         }
         pieces.push(piece);
         at = start + len;
         plain = at;
      } else {
         at = start + 1;
      }
   }
   if plain < content.len() {
      pieces.push(Piece::Text(&content[plain..]));
   }
   pieces
}

/// Names for the markup a message mentions.
pub trait Names {
   fn user(&self, id: u64) -> Option<String>;
   fn role(&self, id: u64) -> Option<String>;
   fn channel(&self, id: u64) -> Option<String>;
   /// A Unix time in seconds as the reader's clock shows it.
   fn time(&self, seconds: i64) -> Option<String>;
}

/// The content as Discord would read it out: mentions by name, custom emojis
/// as `:name:`, timestamps as times.
#[must_use]
pub fn render_markup(pieces: &[Piece<'_>], names: &impl Names) -> String {
   let name = |found: Option<String>, fallback: &str| {
      found
         .map(|name| sanitize(&name, MAX_LABEL_CHARS))
         .filter(|name| !name.is_empty())
         .unwrap_or_else(|| fallback.to_owned())
   };
   let mut out = String::new();
   for piece in pieces {
      match *piece {
         Piece::Text(text) => out.push_str(text),
         Piece::User(id) => {
            out.push('@');
            out.push_str(&name(names.user(id), "user"));
         },
         Piece::Role(id) => {
            out.push('@');
            out.push_str(&name(names.role(id), "role"));
         },
         Piece::Channel(id) => {
            out.push('#');
            out.push_str(&name(names.channel(id), "channel"));
         },
         Piece::Emoji(emoji) => {
            out.push(':');
            out.push_str(emoji);
            out.push(':');
         },
         Piece::Time(seconds) => out.push_str(&names.time(seconds).unwrap_or_default()),
      }
   }
   out
}

/// What a message carries besides its text, for the preview's placeholders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
   pub attachments: usize,
   pub voice:       bool,
   /// The first sticker's name, empty when it has none.
   pub sticker:     Option<String>,
   /// The poll's question, empty when it has none.
   pub poll:        Option<String>,
   /// The first forwarded message's text, empty when it has none.
   pub forwarded:   Option<String>,
   /// The first embed's title or description, empty when it has neither.
   pub embed:       Option<String>,
}

/// The preview line, and whether it is only placeholders.
#[must_use]
pub fn preview(text: &str, extras: &Extras) -> (String, bool) {
   let text = sanitize(text, MAX_PREVIEW_CHARS);
   let mut parts = Vec::new();
   if extras.attachments > 0 {
      parts.push(if extras.voice {
         "[Voice Message]".to_owned()
      } else if extras.attachments == 1 {
         "[Attachment]".to_owned()
      } else {
         format!("[{} Attachments]", extras.attachments)
      });
   }
   let labelled = |label: &str, value: &str, max: usize, bare: &str, joiner: &str| {
      let value = sanitize(value, max);
      if value.is_empty() {
         bare.to_owned()
      } else {
         format!("[{label}{joiner}{value}")
      }
   };
   if let Some(name) = &extras.sticker {
      let value = sanitize(name, 40);
      parts.push(if value.is_empty() {
         "[Sticker]".to_owned()
      } else {
         format!("[Sticker: {value}]")
      });
   }
   if let Some(question) = &extras.poll {
      let value = sanitize(question, 80);
      parts.push(if value.is_empty() {
         "[Poll]".to_owned()
      } else {
         format!("[Poll: {value}]")
      });
   }
   if let Some(forwarded) = &extras.forwarded {
      parts.push(labelled("Forwarded", forwarded, 160, "[Forwarded Message]", "] "));
   }
   if text.is_empty()
      && parts.is_empty()
      && let Some(embed) = &extras.embed
   {
      parts.push(labelled("Embed", embed, 160, "[Embed]", "] "));
   }
   match (text.is_empty(), parts.is_empty()) {
      (false, false) => (sanitize(&format!("{text} {}", parts.join(" ")), MAX_PREVIEW_CHARS), false),
      (false, true) => (text, false),
      (true, false) => (sanitize(&parts.join(" "), MAX_PREVIEW_CHARS), true),
      (true, true) => ("[Message]".to_owned(), true),
   }
}

/// The first role `mention_roles` pings that the reader has, by `roles`, the
/// server's `(id, name, color)` list.
#[must_use]
pub fn matched_role(
   mention_roles: &[u64],
   mine: &[u64],
   roles: &[(u64, String, u32)],
) -> Option<RoleHit> {
   let id = mention_roles.iter().find(|role| mine.contains(role))?;
   let (name, color) = roles
      .iter()
      .find(|(role, ..)| role == id)
      .map_or(("", 0), |(_, name, color)| (name.as_str(), *color));
   let name = sanitize(name, 40);
   Some(RoleHit {
      name:  if name.is_empty() { "Role".to_owned() } else { name },
      color: (1..=0x00FF_FFFF).contains(&color).then_some(color),
   })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleHit {
   pub name:  String,
   pub color: Option<u32>,
}

/// What a message is to the reader, gathered by the plugin.
#[expect(clippy::struct_excessive_bools, reason = "independent facts about one message")]
#[derive(Clone, Debug, Default)]
pub struct Facts {
   /// In a DM or group DM rather than a server.
   pub private:           bool,
   pub group_dm:          bool,
   pub mentions_me:       bool,
   pub reply:             bool,
   pub role:              Option<RoleHit>,
   pub everyone:          bool,
   /// The content says `@here` and not `@everyone`.
   pub here_only:         bool,
   pub suppress_roles:    bool,
   pub suppress_everyone: bool,
}

/// The settings that pick which pings make banners.
#[expect(clippy::struct_excessive_bools, reason = "one switch per setting")]
#[derive(Clone, Copy, Debug)]
pub struct Filters {
   pub show_dms:      bool,
   pub show_mentions: bool,
   pub show_roles:    bool,
   pub show_everyone: bool,
   pub respect_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping {
   pub kind:   Kind,
   pub badge:  String,
   pub accent: u32,
}

/// Which banner, if any, a message makes, in the Vencord version's order:
/// DMs, then direct mentions and replies, then roles, then `@everyone`.
#[must_use]
pub fn classify(facts: &Facts, filters: &Filters) -> Option<Ping> {
   let ping = |kind: Kind, badge: &str| {
      Some(Ping {
         kind,
         badge: badge.to_owned(),
         accent: kind.accent(),
      })
   };
   if facts.private {
      if filters.show_dms {
         return ping(Kind::Dm, if facts.group_dm { "Group DM" } else { "DM" });
      }
      if filters.show_mentions && facts.mentions_me {
         return ping(Kind::Mention, "Mention");
      }
      return None;
   }
   if filters.show_mentions && facts.mentions_me {
      return ping(Kind::Mention, if facts.reply { "Reply" } else { "Mention" });
   }
   if filters.show_roles
      && !(filters.respect_muted && facts.suppress_roles)
      && let Some(role) = &facts.role
   {
      return Some(Ping {
         kind:   Kind::Role,
         badge:  format!("@{}", role.name),
         accent: role.color.unwrap_or(PURPLE),
      });
   }
   if filters.show_everyone
      && facts.everyone
      && !(filters.respect_muted && facts.suppress_everyone)
   {
      return ping(Kind::Everyone, if facts.here_only { "@here" } else { "@everyone" });
   }
   None
}

/// A mute as Discord stores it: on, until `end` (an ISO time) or for good.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mute {
   pub muted: bool,
   pub end:   Option<String>,
}

impl Mute {
   /// Whether it still holds at `now`, an ISO time in UTC.
   #[must_use]
   pub fn active(&self, now: &str) -> bool {
      // Both are UTC, so the first 19 characters order them.
      let head = |time: &str| time.get(..19).unwrap_or(time).to_owned();
      self.muted && self.end.as_deref().is_none_or(|end| head(end) > head(now))
   }
}

/// A server's (or the DMs') notification settings, as far as banners care.
#[derive(Clone, Debug, Default)]
pub struct GuildSettings {
   pub mute:              Mute,
   pub suppress_everyone: bool,
   pub suppress_roles:    bool,
   /// Per channel or category.
   pub overrides:         Vec<(u64, Mute)>,
}

impl GuildSettings {
   /// Whether the server, or any of `channels` (the channel, its parent and
   /// their category), is muted at `now`.
   #[must_use]
   pub fn muted(&self, channels: &[u64], now: &str) -> bool {
      self.mute.active(now)
         || self
            .overrides
            .iter()
            .any(|(channel, mute)| channels.contains(channel) && mute.active(now))
   }
}

/// `ms` since the Unix epoch as `YYYY-MM-DDTHH:MM:SS` in UTC.
#[must_use]
pub fn iso_utc(ms: u64) -> String {
   let seconds = ms / 1000;
   let (year, month, day) = civil(i64::try_from(seconds / 86_400).unwrap_or(0));
   let rest = seconds % 86_400;
   format!(
      "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
      rest / 3600,
      rest / 60 % 60,
      rest % 60
   )
}

/// The proleptic Gregorian date `days` after 1970-01-01.
#[expect(
   clippy::cast_possible_truncation,
   clippy::cast_sign_loss,
   reason = "day is 1 to 31 and month 1 to 12"
)]
const fn civil(days: i64) -> (i64, u32, u32) {
   let z = days + 719_468;
   let era = z.div_euclid(146_097);
   let doe = z.rem_euclid(146_097);
   let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
   let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
   let mp = (5 * doy + 2) / 153;
   let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
   let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
   let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
   (year, month, day)
}

/// A Unix time in seconds as `HH:MM` on a clock `offset` seconds east of UTC.
#[must_use]
pub fn clock(seconds: i64, offset: i32) -> String {
   let local = (seconds + i64::from(offset)).rem_euclid(86_400);
   format!("{:02}:{:02}", local / 3600, local / 60 % 60)
}

/// The banner time setting in milliseconds, 1 to 60 seconds.
#[must_use]
pub fn duration_ms(seconds: f64) -> u64 {
   let seconds = if seconds.is_finite() { seconds.clamp(1.0, 60.0) } else { 5.0 };
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1000..=60000"
   )]
   let ms = (seconds * 1000.0).round() as u64;
   ms
}

/// The stack size setting, 1 to 15 banners.
#[must_use]
pub fn max_banners(count: f64) -> usize {
   if !count.is_finite() {
      return 4;
   }
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1..=15"
   )]
   let count = count.floor().clamp(1.0, 15.0) as usize;
   count
}

/// Message ids already handled, so a gateway resend never shows twice.
#[derive(Debug, Default)]
pub struct Seen(std::collections::VecDeque<u64>);

impl Seen {
   const MAX: usize = 250;

   /// Records `id`, false when it was already there.
   pub fn first(&mut self, id: u64) -> bool {
      if self.0.contains(&id) {
         return false;
      }
      if self.0.len() == Self::MAX {
         self.0.pop_front();
      }
      self.0.push_back(id);
      true
   }
}

/// The banners the settings page's Test Banner button cycles through.
#[must_use]
pub fn sample(index: usize, avatar: &str, jump: Option<String>) -> Banner {
   let (kind, badge, accent, source, channel, author, text) = [
      (
         Kind::Mention,
         "Mention",
         GOLD,
         "Phoenix Lounge",
         Some("#general"),
         "Nunny",
         "Hey @you! PingBanners is live on Phoenix. Press Jump on a real ping to go straight to it.",
      ),
      (
         Kind::Dm,
         "DM",
         BLURPLE,
         "Direct Message",
         None,
         "Wumpus",
         "Are you free for a quick game tonight? [Attachment]",
      ),
      (
         Kind::Role,
         "@Squad",
         0x002D_C770,
         "Gaming Hub",
         Some("#lfg-raids"),
         "Raid Leader",
         "@Squad Starting lobby in 5 minutes, grab your loadouts!",
      ),
      (
         Kind::Everyone,
         "@here",
         RED,
         "Community Announcements",
         Some("#announcements"),
         "Server Bot",
         "@here Patch notes for the weekend event are now posted.",
      ),
   ][index % 4];
   Banner {
      kind,
      badge: badge.to_owned(),
      accent,
      source_icon: None,
      source_fallback: if channel.is_some() { acronym(source) } else { "DM".to_owned() },
      source_title: source.to_owned(),
      channel_label: channel.map(str::to_owned),
      author: author.to_owned(),
      avatar: avatar.to_owned(),
      preview: text.to_owned(),
      placeholder: false,
      jump,
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   struct Book;

   impl Names for Book {
      fn user(&self, id: u64) -> Option<String> {
         (id == 111_111_111_111_111_111).then(|| "Nunny".to_owned())
      }

      fn role(&self, id: u64) -> Option<String> {
         (id == 222_222_222_222_222_222).then(|| "Squad".to_owned())
      }

      fn channel(&self, id: u64) -> Option<String> {
         (id == 333_333_333_333_333_333).then(|| "general\u{202E}".to_owned())
      }

      fn time(&self, seconds: i64) -> Option<String> {
         Some(clock(seconds, 0))
      }
   }

   fn filters() -> Filters {
      Filters {
         show_dms:      true,
         show_mentions: true,
         show_roles:    true,
         show_everyone: false,
         respect_muted: true,
      }
   }

   #[test]
   fn sanitize_strips_controls_and_bidi_and_cuts() {
      assert_eq!(sanitize("  a\u{0}b\u{202E}c \n\t d  ", 80), "a b c d");
      assert_eq!(sanitize("abcdef", 4), "abc…");
      assert_eq!(sanitize("ab cdef", 4), "ab…");
      assert_eq!(sanitize("héllo", 5), "héllo");
      assert_eq!(sanitize("x", 0), "");
   }

   #[test]
   fn image_hashes() {
      assert!(is_image_hash("a_0123456789abcdef0123456789abcdef"));
      assert!(!is_image_hash("../../evil"));
      assert!(!is_image_hash("0123"));
   }

   #[test]
   fn acronyms() {
      assert_eq!(acronym("vencord lounge"), "VL");
      assert_eq!(acronym("  "), "?");
      assert_eq!(acronym("one two three"), "OT");
   }

   #[test]
   fn urls_stay_on_discords_cdn() {
      let hash = "0123456789abcdef0123456789abcdef";
      assert_eq!(
         avatar_url(5, Some(7), Some(hash), Some("ffffffffffffffff"), None),
         format!("https://cdn.discordapp.com/guilds/7/users/5/avatars/{hash}.png?size=64")
      );
      assert_eq!(
         avatar_url(5, None, Some(hash), Some(hash), None),
         format!("https://cdn.discordapp.com/avatars/5/{hash}.png?size=64")
      );
      assert_eq!(
         avatar_url(343_746_920_961_015_808, None, None, Some("bad/hash"), Some("0")),
         format!(
            "https://cdn.discordapp.com/embed/avatars/{}.png",
            (343_746_920_961_015_808u64 >> 22) % 6
         )
      );
      assert_eq!(
         default_avatar_url(1, Some("1337")),
         "https://cdn.discordapp.com/embed/avatars/2.png"
      );
      assert_eq!(guild_icon_url(9, "x"), None);
   }

   #[test]
   fn jump_links() {
      assert_eq!(jump_link(Some(1), 2, Some(3)), "discord://-/channels/1/2/3");
      assert_eq!(jump_link(None, 2, None), "discord://-/channels/@me/2");
   }

   #[test]
   fn markup_reads_as_names() {
      let content = "hi <@111111111111111111> and <@!111111111111111111>, <@&222222222222222222> \
                     in <#333333333333333333> <a:blob_dance:444444444444444444> at <t:3600:R> \
                     <@999999999999999999> <not markup> <t:abc> 1 < 2";
      let pieces = parse_markup(content);
      assert_eq!(
         sanitize(&render_markup(&pieces, &Book), MAX_PREVIEW_CHARS),
         "hi @Nunny and @Nunny, @Squad in #general :blob_dance: at 01:00 @user <not markup> <t:abc> \
          1 < 2"
      );
   }

   #[test]
   fn markup_cuts_long_content_on_a_char_boundary() {
      let long = "é".repeat(MAX_CONTENT_CHARS + 10);
      let pieces = parse_markup(&long);
      assert_eq!(pieces, vec![Piece::Text(&long[..MAX_CONTENT_CHARS * 2])]);
   }

   #[test]
   fn previews() {
      let none = Extras::default();
      assert_eq!(preview("hello", &none), ("hello".to_owned(), false));
      assert_eq!(preview("", &none), ("[Message]".to_owned(), true));
      let files = Extras {
         attachments: 3,
         ..Extras::default()
      };
      assert_eq!(preview("look", &files), ("look [3 Attachments]".to_owned(), false));
      let voice = Extras {
         attachments: 1,
         voice: true,
         ..Extras::default()
      };
      assert_eq!(preview("", &voice), ("[Voice Message]".to_owned(), true));
      let rich = Extras {
         sticker: Some(String::new()),
         poll: Some("Pizza?".to_owned()),
         forwarded: Some("fwd text".to_owned()),
         embed: Some("ignored".to_owned()),
         ..Extras::default()
      };
      assert_eq!(
         preview("", &rich),
         ("[Sticker] [Poll: Pizza?] [Forwarded] fwd text".to_owned(), true)
      );
      let embed = Extras {
         embed: Some(String::new()),
         ..Extras::default()
      };
      assert_eq!(preview("", &embed), ("[Embed]".to_owned(), true));
   }

   #[test]
   fn roles_match_the_readers_own() {
      let roles = vec![(1, "Squad".to_owned(), 0x002D_C770), (2, "Mods".to_owned(), 0)];
      assert_eq!(
         matched_role(&[2, 1], &[1], &roles),
         Some(RoleHit {
            name:  "Squad".to_owned(),
            color: Some(0x002D_C770),
         })
      );
      assert_eq!(
         matched_role(&[2], &[2], &roles),
         Some(RoleHit {
            name:  "Mods".to_owned(),
            color: None,
         })
      );
      assert_eq!(matched_role(&[3], &[1], &roles), None);
   }

   #[test]
   fn classification_follows_the_vencord_order() {
      let dm = Facts {
         private: true,
         ..Facts::default()
      };
      assert_eq!(classify(&dm, &filters()).map(|ping| ping.kind), Some(Kind::Dm));
      let group = Facts {
         private: true,
         group_dm: true,
         ..Facts::default()
      };
      assert_eq!(classify(&group, &filters()).unwrap().badge, "Group DM");
      let no_dms = Filters {
         show_dms: false,
         ..filters()
      };
      assert_eq!(classify(&dm, &no_dms), None);

      let reply = Facts {
         mentions_me: true,
         reply: true,
         role: Some(RoleHit {
            name:  "Squad".to_owned(),
            color: None,
         }),
         ..Facts::default()
      };
      assert_eq!(classify(&reply, &filters()).unwrap().badge, "Reply");

      let role = Facts {
         role: Some(RoleHit {
            name:  "Squad".to_owned(),
            color: None,
         }),
         ..Facts::default()
      };
      assert_eq!(classify(&role, &filters()).unwrap(), Ping {
         kind:   Kind::Role,
         badge:  "@Squad".to_owned(),
         accent: PURPLE,
      });
      let suppressed = Facts {
         suppress_roles: true,
         ..role.clone()
      };
      assert_eq!(classify(&suppressed, &filters()), None);
      let ignoring_mutes = Filters {
         respect_muted: false,
         ..filters()
      };
      assert!(classify(&suppressed, &ignoring_mutes).is_some());

      let here = Facts {
         everyone: true,
         here_only: true,
         ..Facts::default()
      };
      assert_eq!(classify(&here, &filters()), None);
      let everyone_on = Filters {
         show_everyone: true,
         ..filters()
      };
      assert_eq!(classify(&here, &everyone_on).unwrap().badge, "@here");
   }

   #[test]
   fn mutes_end_on_time() {
      let now = "2026-12-15T12:00:00";
      let forever = Mute {
         muted: true,
         end:   None,
      };
      let later = Mute {
         muted: true,
         end:   Some("2026-12-15T13:00:00.000000+00:00".to_owned()),
      };
      let over = Mute {
         muted: true,
         end:   Some("2026-12-15T11:59:59.000000+00:00".to_owned()),
      };
      assert!(forever.active(now));
      assert!(later.active(now));
      assert!(!over.active(now));
      assert!(!Mute::default().active(now));

      let settings = GuildSettings {
         overrides: vec![(10, later), (20, over)],
         ..GuildSettings::default()
      };
      assert!(settings.muted(&[5, 10], now));
      assert!(!settings.muted(&[20], now));
   }

   #[test]
   fn clocks_and_dates() {
      assert_eq!(iso_utc(0), "1970-01-01T00:00:00");
      assert_eq!(iso_utc(1_797_336_000_000), "2026-12-15T12:00:00");
      assert_eq!(iso_utc(951_782_400_000), "2000-02-29T00:00:00");
      assert_eq!(clock(3600 + 60 * 5, 3600), "02:05");
      assert_eq!(clock(0, -3600), "23:00");
   }

   #[test]
   fn settings_are_clamped() {
      assert_eq!(duration_ms(5.0), 5000);
      assert_eq!(duration_ms(0.0), 1000);
      assert_eq!(duration_ms(f64::NAN), 5000);
      assert_eq!(duration_ms(500.0), 60_000);
      assert_eq!(max_banners(4.0), 4);
      assert_eq!(max_banners(0.0), 1);
      assert_eq!(max_banners(99.0), 15);
      assert_eq!(max_banners(f64::INFINITY), 4);
   }

   #[test]
   fn seen_ids_are_bounded() {
      let mut seen = Seen::default();
      assert!(seen.first(1));
      assert!(!seen.first(1));
      for id in 2..=251 {
         assert!(seen.first(id));
      }
      assert!(seen.first(1));
   }

   #[test]
   fn native_banner_text() {
      let banner = sample(0, "https://cdn.discordapp.com/embed/avatars/0.png", None);
      let (title, body) = banner.native();
      assert_eq!(title, "Nunny • Phoenix Lounge • #general");
      assert!(body.starts_with("Mention: Hey @you!"));
      assert_eq!(sample(1, "", None).source_fallback, "DM");
      assert_eq!(sample(2, "", None).source_fallback, "GH");
   }
}
