// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 Nunny

//! PingBanners for Discord Phoenix, as a Sunbird plugin: a stack of banners
//! at the top right of Discord's window for DMs and pings, naming the server
//! and channel each came from, with Jump and Dismiss. On phones, or with the
//! Discord notification style, it uses Discord's own notification banner.
//!
//! The stack needs Sunbird's floating panels, which came after Sunbird 0.8.4:
//! build with the `panel` feature for a Sunbird that has them. Without it the
//! plugin loads on 0.8.4 and shows every ping as Discord's own notification.

mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Banner,
   Extras,
   Facts,
   Filters,
   GuildSettings,
   Mute,
   Names,
   Piece,
   Seen,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      defer,
      local_offset,
      now,
      sleep,
   },
   json::{
      Kind as JsonKind,
      Value,
   },
   log::{
      Level,
      write,
   },
   settings::{
      self,
      Choice as SettingChoice,
      Kind as SettingKind,
      Select as SettingSelect,
      Spec,
      SwitchSpec,
   },
   stores::{
      self,
      sql,
   },
   types::Place,
   ui::{
      Align,
      Badge,
      Button,
      ButtonStyle,
      Component,
      Image,
      Mounted,
      Node,
      PictureShape,
      Progress,
      Space,
      Stack,
      Text,
      TextStyle,
      current_place,
      notify_picture,
      open_url,
   },
};
use sunbird_sdk::Event as GatewayEvent;
#[cfg(feature = "panel")]
use sunbird::plugin::ui::{
   FloatingPanel,
   PanelHeight,
   PanelWidth,
   open_floating_panel,
};

const DURATION: &str = "duration";
const MAX_BANNERS: &str = "maxBanners";
const IGNORE_CURRENT: &str = "ignoreCurrentChannel";
const RESPECT_MUTED: &str = "respectMuted";
const SHOW_DMS: &str = "showDMs";
const SHOW_MENTIONS: &str = "showMentions";
const SHOW_ROLES: &str = "showRoleMentions";
const SHOW_EVERYONE: &str = "showEveryone";
const STYLE: &str = "style";
const TEST: &str = "testBanner";

const STYLE_STACK: &str = "stack";
const STYLE_NATIVE: &str = "native";

/// Nodes that send nothing.
const INERT: u32 = 0;
/// The banner stack's root, which gets `dismissed` when its panel is closed.
const ROOT: u32 = 1;
/// The ticker that counts banners down.
const TICK: u32 = 2;
/// A banner's buttons are tagged `seq << 2 | action`, with `seq` from 1.
const JUMP: u32 = 1;
const DISMISS: u32 = 2;

const TICK_MS: u32 = 250;
#[cfg(feature = "panel")]
const PANEL_WIDTH: f32 = 360.0;
/// Past any window's width, which the host holds to the right edge.
#[cfg(feature = "panel")]
const FAR_RIGHT: f32 = 100_000.0;
/// Channel mentions looked up per message, each one query.
const MAX_CHANNEL_NAMES: usize = 5;

const CHANNEL: &str = "SELECT CAST(v AS TEXT) FROM channels WHERE k LIKE ? LIMIT 1";
const GUILD: &str = "SELECT CAST(v AS TEXT) FROM guilds WHERE k = ? LIMIT 1";
const MEMBER: &str = "SELECT CAST(v AS TEXT) FROM members WHERE k = ? LIMIT 1";
const USER: &str = "SELECT CAST(v AS TEXT) FROM users WHERE k = ? LIMIT 1";
const RELATIONSHIP: &str = "SELECT CAST(v AS TEXT) FROM relationships WHERE k = ? OR \
                            CAST(json_extract(CAST(v AS TEXT), '$.id') AS TEXT) = ? LIMIT 1";
const GUILD_SETTINGS: &str = "SELECT CAST(v AS TEXT) FROM user_guild_settings WHERE k = ? OR \
                              CAST(json_extract(CAST(v AS TEXT), '$.guild_id') AS TEXT) = ? \
                              LIMIT 1";
const DM_SETTINGS: &str = "SELECT CAST(v AS TEXT) FROM user_guild_settings WHERE \
                           json_extract(CAST(v AS TEXT), '$.guild_id') IS NULL LIMIT 1";

// What MESSAGE_CREATE carries that banners read. Ids arrive as strings, which
// `unsigned` reads.

#[derive(sunbird_sdk::FromJson)]
struct Message {
   id:                u64,
   channel_id:        u64,
   guild_id:          Option<u64>,
   #[json(rename = "type", default)]
   kind:              u32,
   #[json(default)]
   flags:             u64,
   #[json(default)]
   content:           String,
   author:            Author,
   member:            Option<Member>,
   #[json(default)]
   mentions:          Vec<Mentioned>,
   #[json(default)]
   mention_roles:     Vec<u64>,
   #[json(default)]
   mention_everyone:  bool,
   #[json(default)]
   attachments:       Vec<Attachment>,
   #[json(default)]
   embeds:            Vec<Embed>,
   #[json(default)]
   sticker_items:     Vec<Sticker>,
   poll:              Option<Poll>,
   #[json(default)]
   message_snapshots: Vec<Snapshot>,
}

#[derive(sunbird_sdk::FromJson)]
struct Author {
   id:            u64,
   username:      Option<String>,
   global_name:   Option<String>,
   avatar:        Option<String>,
   discriminator: Option<String>,
}

#[derive(sunbird_sdk::FromJson)]
struct Member {
   nick:   Option<String>,
   avatar: Option<String>,
}

#[derive(sunbird_sdk::FromJson)]
struct Mentioned {
   id:          u64,
   username:    Option<String>,
   global_name: Option<String>,
   member:      Option<Member>,
}

#[derive(sunbird_sdk::FromJson)]
struct Attachment {
   #[json(default)]
   flags: u64,
}

#[derive(sunbird_sdk::FromJson)]
struct Embed {
   title:       Option<String>,
   description: Option<String>,
}

#[derive(sunbird_sdk::FromJson)]
struct Sticker {
   name: Option<String>,
}

#[derive(sunbird_sdk::FromJson)]
struct Poll {
   question: Option<PollMedia>,
}

#[derive(sunbird_sdk::FromJson)]
struct PollMedia {
   text: Option<String>,
}

#[derive(sunbird_sdk::FromJson)]
struct Snapshot {
   message: Option<Snapshotted>,
}

#[derive(sunbird_sdk::FromJson)]
struct Snapshotted {
   content: Option<String>,
}

struct Options {
   duration_ms:    u64,
   max_banners:    usize,
   ignore_current: bool,
   native:         bool,
   filters:        Filters,
}

impl Options {
   fn load() -> Self {
      let switch = |key: &str, default: bool| {
         match settings::get(key) {
            settings::Value::Switch(on) => on,
            _ => default,
         }
      };
      let number = |key: &str, default: f64| {
         match settings::get(key) {
            settings::Value::Number(value) => value,
            settings::Value::Text(text) => text.trim().parse().unwrap_or(default),
            _ => default,
         }
      };
      let native = matches!(settings::get(STYLE), settings::Value::Text(style) if style == STYLE_NATIVE);
      Self {
         duration_ms: logic::duration_ms(number(DURATION, 5.0)),
         max_banners: logic::max_banners(number(MAX_BANNERS, 4.0)),
         ignore_current: switch(IGNORE_CURRENT, true),
         native,
         filters: Filters {
            show_dms:      switch(SHOW_DMS, true),
            show_mentions: switch(SHOW_MENTIONS, true),
            show_roles:    switch(SHOW_ROLES, true),
            show_everyone: switch(SHOW_EVERYONE, false),
            respect_muted: switch(RESPECT_MUTED, true),
         },
      }
   }
}

fn specs() -> Vec<Spec> {
   let spec = |key: &str, title: &str, description: &str, kind: SettingKind| {
      Spec {
         key: key.to_owned(),
         title: title.to_owned(),
         description: Some(description.to_owned()),
         kind,
      }
   };
   let switch = |default: bool| SettingKind::Switch(SwitchSpec { default, holds: None });
   let mut specs = Vec::new();
   if cfg!(feature = "panel") {
      specs.push(
         spec(
            STYLE,
            "Style",
            "A stack of banners at the top right of Discord (Desktop), or Discord's own \
             notification banner (also on phones)",
            SettingKind::Select(SettingSelect {
               options: vec![
                  SettingChoice {
                     value: STYLE_STACK.to_owned(),
                     label: "Banner stack".to_owned(),
                  },
                  SettingChoice {
                     value: STYLE_NATIVE.to_owned(),
                     label: "Discord notification".to_owned(),
                  },
               ],
               default: STYLE_STACK.to_owned(),
            }),
         ),
      );
   }
   specs.extend([
      spec(
         DURATION,
         "Duration",
         "Seconds each banner stays, from 1 to 60",
         SettingKind::Number(5.0),
      ),
      spec(
         MAX_BANNERS,
         "Max banners",
         "Banners stacked at once, from 1 to 15. The oldest goes first",
         SettingKind::Number(4.0),
      ),
      spec(
         IGNORE_CURRENT,
         "Ignore current channel",
         "No banners for the channel you have open",
         switch(true),
      ),
      spec(
         RESPECT_MUTED,
         "Respect muted",
         "Follow Discord's server, category and channel mutes, @silent, and @everyone and \
          @role suppression",
         switch(true),
      ),
      spec(SHOW_DMS, "Show DMs", "Banners for DMs and group DMs", switch(true)),
      spec(
         SHOW_MENTIONS,
         "Show mentions",
         "Banners for @you mentions and reply pings",
         switch(true),
      ),
      spec(
         SHOW_ROLES,
         "Show role mentions",
         "Banners for @role mentions of roles you have",
         switch(true),
      ),
      spec(
         SHOW_EVERYONE,
         "Show @everyone",
         "Banners for @everyone and @here",
         switch(false),
      ),
      spec(
         TEST,
         "Test banner",
         "Shows a sample banner. Press again to cycle through Mention, DM, Role and @here",
         SettingKind::Button(None),
      ),
   ]);
   specs
}

/// A banner on screen in the stack.
struct Shown {
   seq:   u32,
   card:  Node,
   bar:   Option<Node>,
   start: u64,
   end:   u64,
   jump:  Option<String>,
}

#[derive(Default)]
struct Banners {
   /// Dropping it closes the panel.
   panel: Option<Mounted>,
   root:  Option<Node>,
   shown: Vec<Shown>,
}

impl Banners {
   fn close(&mut self) {
      self.shown.clear();
      self.root = None;
      self.panel = None;
   }

   /// Takes banner `at` off the stack and leaves the panel open.
   fn take(&mut self, at: usize) -> Shown {
      let gone = self.shown.remove(at);
      if let Some(root) = &self.root {
         root.remove(&gone.card);
      }
      gone
   }

   fn close_if_empty(&mut self) {
      if self.shown.is_empty() {
         self.close();
      }
   }
}

thread_local! {
   static STACK: RefCell<Banners> = RefCell::new(Banners::default());
   static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
   static SUBSCRIPTION: RefCell<Option<Subscription>> = const { RefCell::new(None) };
   static NEXT_SEQ: Cell<u32> = const { Cell::new(1) };
   static TICKING: Cell<bool> = const { Cell::new(false) };
   /// Set once the host refuses a floating panel, as phones do.
   static NO_PANEL: Cell<bool> = const { Cell::new(false) };
   static TEST_COUNT: Cell<usize> = const { Cell::new(0) };
}

fn warn(text: &str) {
   write(Level::Warn, &format!("ping-banners: {text}"));
}

fn cell_text(cell: stores::Cell) -> Option<String> {
   match cell {
      stores::Cell::Text(text) => Some(text),
      stores::Cell::Blob(bytes) => String::from_utf8(bytes).ok(),
      _ => None,
   }
}

/// The first row's JSON value of `query`.
async fn row(query: &str, args: Vec<String>) -> Option<Value> {
   let rows = match sql(query.to_owned(), args).await {
      Ok(rows) => rows,
      Err(err) => {
         warn(&format!("reading the cache: {err}"));
         return None;
      },
   };
   let cell = rows.rows.into_iter().next()?.into_iter().next()?;
   Value::parse(&cell_text(cell)?)
}

/// The cache's key for an id, zero-padded to 20 digits.
fn key(id: u64) -> String {
   format!("{id:020}")
}

fn text(value: &Value, key: &str) -> Option<String> {
   value.get(key)?.text().filter(|text| !text.is_empty())
}

fn id(value: &Value, key: &str) -> Option<u64> {
   value.get(key)?.unsigned()
}

fn flag(value: &Value, key: &str) -> bool {
   value.get(key).and_then(|on| on.boolean()).unwrap_or(false)
}

/// An array's items, or an object's values, since Phoenix keeps some lists by id.
fn items(value: Option<Value>) -> Vec<Value> {
   match value {
      Some(list) if list.kind() == JsonKind::Array => list.items(),
      Some(map) if map.kind() == JsonKind::Object => {
         map.entries().into_iter().map(|(_, item)| item).collect()
      },
      _ => Vec::new(),
   }
}

/// A server field Phoenix keeps on the server or under its `properties`.
fn guild_field(guild: &Value, key: &str) -> Option<String> {
   guild
      .get("properties")
      .and_then(|properties| text(&properties, key))
      .or_else(|| text(guild, key))
}

async fn channel_row(id: u64) -> Option<Value> {
   row(CHANNEL, vec![format!("%{}", key(id))]).await
}

fn mute(value: &Value) -> Mute {
   Mute {
      muted: flag(value, "muted"),
      end:   value
         .get("mute_config")
         .and_then(|config| text(&config, "end_time")),
   }
}

async fn guild_settings(guild: Option<u64>) -> GuildSettings {
   let found = match guild {
      Some(guild) => row(GUILD_SETTINGS, vec![key(guild), guild.to_string()]).await,
      None => row(DM_SETTINGS, Vec::new()).await,
   };
   let Some(found) = found else {
      return GuildSettings::default();
   };
   GuildSettings {
      mute:              mute(&found),
      suppress_everyone: flag(&found, "suppress_everyone"),
      suppress_roles:    flag(&found, "suppress_roles"),
      overrides:         items(found.get("channel_overrides"))
         .iter()
         .filter_map(|channel| Some((id(channel, "channel_id")?, mute(channel))))
         .collect(),
   }
}

/// Whether the author is blocked, and the reader's friend nickname for them.
async fn relationship(user: u64) -> (bool, Option<String>) {
   let Some(found) = row(RELATIONSHIP, vec![key(user), user.to_string()]).await else {
      return (false, None);
   };
   let kind = found.get("type").and_then(|kind| kind.unsigned());
   (
      kind == Some(u64::from(logic::BLOCKED)),
      text(&found, "nickname"),
   )
}

/// The server's roles as `(id, name, color)`.
fn roles(guild: &Value) -> Vec<(u64, String, u32)> {
   items(guild.get("roles"))
      .iter()
      .filter_map(|role| {
         let number = |found: Option<Value>| found.and_then(|color| color.unsigned());
         let color = number(role.get("colors").and_then(|colors| colors.get("primary_color")))
            .or_else(|| number(role.get("color")))
            .and_then(|color| u32::try_from(color).ok())
            .unwrap_or(0);
         Some((id(role, "id")?, text(role, "name").unwrap_or_default(), color))
      })
      .collect()
}

async fn my_roles(guild: u64, me: u64) -> Vec<u64> {
   let Some(member) = row(MEMBER, vec![format!("{}:{}", key(guild), key(me))]).await else {
      return Vec::new();
   };
   items(member.get("roles"))
      .iter()
      .filter_map(Value::unsigned)
      .collect()
}

struct Lookup<'message> {
   message:  &'message Message,
   roles:    Vec<(u64, String, u32)>,
   channels: Vec<(u64, String)>,
}

impl Names for Lookup<'_> {
   fn user(&self, id: u64) -> Option<String> {
      let mentioned = self.message.mentions.iter().find(|user| user.id == id)?;
      mentioned
         .member
         .as_ref()
         .and_then(|member| member.nick.clone())
         .or_else(|| mentioned.global_name.clone())
         .or_else(|| mentioned.username.clone())
   }

   fn role(&self, id: u64) -> Option<String> {
      self
         .roles
         .iter()
         .find(|(role, ..)| *role == id)
         .map(|(_, name, _)| name.clone())
   }

   fn channel(&self, id: u64) -> Option<String> {
      self
         .channels
         .iter()
         .find(|(channel, _)| *channel == id)
         .map(|(_, name)| name.clone())
   }

   fn time(&self, seconds: i64) -> Option<String> {
      let at = u64::try_from(seconds).ok()?.checked_mul(1000)?;
      Some(logic::clock(seconds, local_offset(at).unwrap_or(0)))
   }
}

fn extras(message: &Message) -> Extras {
   let first_text = |title: &Option<String>, description: &Option<String>| {
      title
         .clone()
         .filter(|title| !title.is_empty())
         .or_else(|| description.clone())
         .unwrap_or_default()
   };
   Extras {
      attachments: message.attachments.len(),
      voice:       message
         .attachments
         .iter()
         .any(|attachment| attachment.flags & logic::VOICE_MESSAGE != 0),
      sticker:     message
         .sticker_items
         .first()
         .map(|sticker| sticker.name.clone().unwrap_or_default()),
      poll:        message.poll.as_ref().map(|poll| {
         poll
            .question
            .as_ref()
            .and_then(|question| question.text.clone())
            .unwrap_or_default()
      }),
      forwarded:   message.message_snapshots.first().map(|snapshot| {
         snapshot
            .message
            .as_ref()
            .and_then(|message| message.content.clone())
            .unwrap_or_default()
      }),
      embed:       message
         .embeds
         .first()
         .map(|embed| first_text(&embed.title, &embed.description)),
   }
}

/// The banner `message` makes, or none.
#[expect(clippy::too_many_lines, reason = "the Vencord version's checks, in its order")]
async fn banner_for(message: &Message, me: u64, options: &Options) -> Option<Banner> {
   let filters = &options.filters;
   let mentions_me = message.mentions.iter().any(|user| user.id == me);
   if !logic::CHAT_MESSAGE_TYPES.contains(&message.kind) && !mentions_me {
      return None;
   }
   if options.ignore_current && current_place().channel == Some(message.channel_id) {
      return None;
   }
   if filters.respect_muted && message.flags & logic::SUPPRESS_NOTIFICATIONS != 0 {
      return None;
   }
   let (blocked, friend_nickname) = relationship(message.author.id).await;
   if blocked {
      return None;
   }

   let channel = channel_row(message.channel_id).await;
   let channel_kind = channel
      .as_ref()
      .and_then(|channel| channel.get("type"))
      .and_then(|kind| kind.unsigned());
   let guild_id = message
      .guild_id
      .or_else(|| channel.as_ref().and_then(|channel| id(channel, "guild_id")));
   let parent = channel.as_ref().and_then(|channel| id(channel, "parent_id"));

   let guild_settings = guild_settings(guild_id).await;
   if filters.respect_muted {
      // A thread's parent is a channel whose own parent is its category.
      let mut muted_by = vec![message.channel_id];
      if let Some(parent) = parent {
         muted_by.push(parent);
         if let Some(category) = channel_row(parent)
            .await
            .and_then(|parent| id(&parent, "parent_id"))
         {
            muted_by.push(category);
         }
      }
      if guild_settings.muted(&muted_by, &logic::iso_utc(now())) {
         return None;
      }
   }

   let guild = match guild_id {
      Some(guild) => row(GUILD, vec![key(guild)]).await,
      None => None,
   };
   let guild_roles = guild.as_ref().map_or_else(Vec::new, roles);
   let role = match guild_id {
      Some(guild) if filters.show_roles && !message.mention_roles.is_empty() => {
         logic::matched_role(&message.mention_roles, &my_roles(guild, me).await, &guild_roles)
      },
      _ => None,
   };
   let facts = Facts {
      private: guild_id.is_none(),
      group_dm: channel_kind == Some(u64::from(logic::GROUP_DM)),
      mentions_me,
      reply: message.kind == logic::REPLY,
      role,
      everyone: message.mention_everyone,
      here_only: message.content.contains("@here") && !message.content.contains("@everyone"),
      suppress_roles: guild_settings.suppress_roles,
      suppress_everyone: guild_settings.suppress_everyone,
   };
   let ping = logic::classify(&facts, filters)?;

   let channel_name = channel.as_ref().and_then(|channel| text(channel, "name"));
   let (source_title, channel_label, source_icon, source_fallback) = match guild_id {
      Some(guild_id) => {
         let name = guild
            .as_ref()
            .and_then(|guild| guild_field(guild, "name"))
            .map(|name| logic::sanitize(&name, logic::MAX_LABEL_CHARS))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Server".to_owned());
         let channel = channel_name
            .map(|name| logic::sanitize(&name, logic::MAX_LABEL_CHARS))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "channel".to_owned());
         let icon = guild
            .as_ref()
            .and_then(|guild| guild_field(guild, "icon"))
            .and_then(|hash| logic::guild_icon_url(guild_id, &hash));
         (name.clone(), Some(format!("#{channel}")), icon, logic::acronym(&name))
      },
      None if facts.group_dm => {
         let name = channel_name
            .map(|name| logic::sanitize(&name, logic::MAX_LABEL_CHARS))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Group DM".to_owned());
         let icon = channel
            .as_ref()
            .and_then(|channel| text(channel, "icon"))
            .and_then(|hash| logic::group_icon_url(message.channel_id, &hash));
         (name.clone(), None, icon, logic::acronym(&name))
      },
      None => ("Direct Message".to_owned(), None, None, "DM".to_owned()),
   };

   let mut channels = Vec::new();
   let pieces = logic::parse_markup(&message.content);
   for piece in &pieces {
      if let Piece::Channel(mentioned) = *piece
         && channels.len() < MAX_CHANNEL_NAMES
         && !channels.iter().any(|(seen, _)| *seen == mentioned)
         && let Some(name) = channel_row(mentioned)
            .await
            .and_then(|found| text(&found, "name"))
      {
         channels.push((mentioned, name));
      }
   }
   let lookup = Lookup {
      message,
      roles: guild_roles,
      channels,
   };
   let (preview, placeholder) =
      logic::preview(&logic::render_markup(&pieces, &lookup), &extras(message));

   let member = message.member.as_ref();
   let author = member
      .and_then(|member| member.nick.clone())
      .filter(|_| guild_id.is_some())
      .or_else(|| message.author.global_name.clone())
      .or(friend_nickname)
      .or_else(|| message.author.username.clone())
      .map(|name| logic::sanitize(&name, logic::MAX_LABEL_CHARS))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| "Unknown User".to_owned());
   let avatar = logic::avatar_url(
      message.author.id,
      guild_id,
      member.and_then(|member| member.avatar.as_deref()),
      message.author.avatar.as_deref(),
      message.author.discriminator.as_deref(),
   );

   Some(Banner {
      kind: ping.kind,
      badge: ping.badge,
      accent: ping.accent,
      source_icon,
      source_fallback,
      source_title,
      channel_label,
      author,
      avatar,
      preview,
      placeholder,
      jump: Some(logic::jump_link(
         guild_id,
         message.channel_id,
         Some(message.id),
      )),
   })
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn node(tag: u32, component: &Component) -> Option<Node> {
   match Node::create(tag, component) {
      Ok(node) => Some(node),
      Err(err) => {
         warn(&format!("drawing a banner: {}", err.name()));
         None
      },
   }
}

fn line(value: String, style: TextStyle, color: Option<u32>) -> Component {
   Component::Text(Text {
      value,
      style,
      color,
   })
}

fn button(label: &str, style: ButtonStyle) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled: false,
   })
}

/// A banner's card, and its countdown bar where the build has one.
fn card(banner: &Banner, seq: u32) -> Option<(Node, Option<Node>)> {
   let card = node(INERT, &Component::Column(stack(Space::Xs, Align::Stretch)))?;

   let top = node(INERT, &Component::Row(stack(Space::Sm, Align::Center)))?;
   let source = match &banner.source_icon {
      Some(url) => {
         node(INERT, &Component::Image(Image {
            url:    url.clone(),
            width:  16,
            height: 16,
         }))
      },
      None => node(INERT, &line(banner.source_fallback.clone(), TextStyle::Label, None)),
   };
   if let Some(source) = source {
      top.insert(&source, None);
   }
   top.insert(&node(INERT, &line(banner.location(), TextStyle::Muted, None))?, None);
   let badge = Node::create_badge(INERT, &Badge {
      text:  banner.badge.clone(),
      color: Some(banner.accent),
   })
   .ok()
   .or_else(|| node(INERT, &line(banner.badge.clone(), TextStyle::Label, Some(banner.accent))));
   if let Some(badge) = badge {
      top.insert(&badge, None);
   }
   card.insert(&top, None);

   let body = node(INERT, &Component::Row(stack(Space::Sm, Align::Start)))?;
   if let Some(avatar) = node(INERT, &Component::Image(Image {
      url:    banner.avatar.clone(),
      width:  32,
      height: 32,
   })) {
      body.insert(&avatar, None);
   }
   let words = node(INERT, &Component::Column(stack(Space::None, Align::Stretch)))?;
   words.insert(&node(INERT, &line(banner.author.clone(), TextStyle::Heading, None))?, None);
   let style = if banner.placeholder {
      TextStyle::Muted
   } else {
      TextStyle::Body
   };
   words.insert(&node(INERT, &line(banner.preview.clone(), style, None))?, None);
   body.insert(&words, None);
   card.insert(&body, None);

   let bar = Node::create_progress(INERT, &Progress {
      value: 1.0,
      label: "Time left".to_owned(),
   })
   .ok();
   if let Some(bar) = &bar {
      card.insert(bar, None);
   }

   let actions = node(INERT, &Component::Row(stack(Space::Sm, Align::Center)))?;
   if banner.jump.is_some() {
      actions.insert(&node((seq << 2) | JUMP, &button("Jump", ButtonStyle::Primary))?, None);
   }
   actions.insert(&node((seq << 2) | DISMISS, &button("Dismiss", ButtonStyle::Secondary))?, None);
   card.insert(&actions, None);
   card.insert(&node(INERT, &Component::Divider)?, None);
   Some((card, bar))
}

#[cfg(feature = "panel")]
fn panel_look() -> FloatingPanel {
   FloatingPanel {
      at:            Some((FAR_RIGHT, 0.0)),
      minimized:     false,
      drag_anywhere: false,
      minimizable:   true,
      closable:      true,
      max_height:    PanelHeight::Fit,
      width:         PanelWidth::Fixed(PANEL_WIDTH),
      min_width:     None,
      max_width:     None,
   }
}

/// Adds `banner` to the stack, opening its panel first. False when the host
/// has no floating panels, as on phones.
fn show_stacked(banner: &Banner, options: &Options) -> bool {
   if NO_PANEL.get() || !cfg!(feature = "panel") {
      return false;
   }
   let seq = NEXT_SEQ.get();
   // Tags keep two bits for the action, so wrap long before u32 runs out.
   NEXT_SEQ.set(if seq >= u32::MAX >> 3 { 1 } else { seq + 1 });
   let Some((card, bar)) = card(banner, seq) else {
      return false;
   };
   let shown = STACK.with_borrow_mut(|stack| {
      while stack.shown.len() >= options.max_banners {
         stack.take(0);
      }
      if stack.panel.is_none() {
         let Some(root) = node(ROOT, &Component::Column(stack_of(Space::Sm))) else {
            return false;
         };
         match open_panel(&root) {
            Ok(panel) => {
               stack.panel = Some(panel);
               stack.root = Some(root);
            },
            Err(err) => {
               warn(&format!("no banner stack here ({err}), using Discord's notifications"));
               NO_PANEL.set(true);
               return false;
            },
         }
      }
      let Some(root) = &stack.root else {
         return false;
      };
      root.insert(&card, None);
      let start = now();
      stack.shown.push(Shown {
         seq,
         card,
         bar,
         start,
         end: start + options.duration_ms,
         jump: banner.jump.clone(),
      });
      true
   });
   if shown && !TICKING.replace(true) {
      defer(TICK, 0);
   }
   shown
}

#[cfg(feature = "panel")]
fn open_panel(root: &Node) -> Result<Mounted, String> {
   open_floating_panel("Pings", panel_look(), root, None).map_err(|err| err.name().to_owned())
}

/// Sunbird 0.8.4 has no floating panels.
#[cfg(not(feature = "panel"))]
fn open_panel(_root: &Node) -> Result<Mounted, String> {
   Err("needs a Sunbird with floating panels".to_owned())
}

fn stack_of(gap: Space) -> Stack {
   stack(gap, Align::Stretch)
}

fn show(banner: &Banner) {
   write(Level::Debug, &format!("ping-banners: {:?} banner", banner.kind));
   let options = Options::load();
   if options.native || !show_stacked(banner, &options) {
      let (title, body) = banner.native();
      notify_picture(&title, Some(&body), false, &banner.avatar, PictureShape::Circle);
   }
}

/// Counts every banner down, drops the ones whose time is up, and says
/// whether any are left.
fn tick() -> bool {
   let at = now();
   STACK.with_borrow_mut(|stack| {
      while let Some(index) = stack.shown.iter().position(|shown| shown.end <= at) {
         stack.take(index);
      }
      stack.close_if_empty();
      for shown in &stack.shown {
         if let Some(bar) = &shown.bar {
            let total = shown.end.saturating_sub(shown.start).max(1);
            #[expect(clippy::cast_precision_loss, reason = "at most 60000 ms")]
            let left = shown.end.saturating_sub(at) as f32 / total as f32;
            let _ = bar.update_progress(&Progress {
               value: left.clamp(0.0, 1.0),
               label: "Time left".to_owned(),
            });
         }
      }
      !stack.shown.is_empty()
   })
}

fn dismiss(seq: u32) -> Option<String> {
   STACK.with_borrow_mut(|stack| {
      let index = stack.shown.iter().position(|shown| shown.seq == seq)?;
      let gone = stack.take(index);
      stack.close_if_empty();
      gone.jump
   })
}

async fn handle(message: Message) {
   let Some(me) = current_user() else {
      return;
   };
   if message.author.id == me || !SEEN.with_borrow_mut(|seen| seen.first(message.id)) {
      return;
   }
   let options = Options::load();
   if let Some(banner) = banner_for(&message, me, &options).await {
      show(&banner);
   }
}

async fn test_banner() {
   let index = TEST_COUNT.get();
   TEST_COUNT.set(index.wrapping_add(1));
   let me = current_user();
   let user = match me {
      Some(me) => row(USER, vec![key(me)]).await,
      None => None,
   };
   let avatar = logic::avatar_url(
      me.unwrap_or(0),
      None,
      None,
      user.as_ref().and_then(|user| text(user, "avatar")).as_deref(),
      user.as_ref().and_then(|user| text(user, "discriminator")).as_deref(),
   );
   let Place { channel, guild } = current_place();
   let jump = channel.map(|channel| logic::jump_link(guild, channel, None));
   show(&logic::sample(index, &avatar, jump));
}

struct PingBanners;

#[sunbird_sdk::plugin(
   grants: [gateway],
   description: "Banners for DMs and pings that name the server and channel they came from, with Jump and Dismiss",
   version: "1.0.0",
   author: "Nunny",
)]
impl Plugin for PingBanners {
   async fn init() -> Result<(), String> {
      settings::define(&specs());
      let all = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      let subscription = subscribe(0, GatewayEvent::MessageCreate.name(), all)
         .map_err(|err| format!("subscribing to MESSAGE_CREATE: {}", err.name()))?;
      SUBSCRIPTION.set(Some(subscription));
      Ok(())
   }

   async fn deferred(tag: u32, _id: u64) {
      if tag != TICK {
         return;
      }
      loop {
         sleep(TICK_MS).await;
         if !tick() {
            break;
         }
      }
      TICKING.set(false);
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      if payload.event() != GatewayEvent::MessageCreate.name() {
         return;
      }
      let Some(message) = Message::from_json(payload.json()) else {
         return;
      };
      handle(message).await;
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (ROOT, Event::Dismissed) => STACK.with_borrow_mut(Banners::close),
         (INERT | ROOT | TICK, _) => {},
         (tag, Event::Press) => {
            let jump = dismiss(tag >> 2);
            if tag & 3 == JUMP
               && let Some(link) = jump
               && let Err(err) = open_url(&link)
            {
               warn(&format!("jumping to the message: {}", err.name()));
            }
         },
         _ => {},
      }
   }

   async fn setting_pressed(key: String) {
      if key == TEST {
         test_banner().await;
      }
   }
}
