/*
 * Vencord, a Discord client mod
 * Copyright (c) 2026 Nunny
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

import { definePluginSettings } from "@api/Settings";
import { Button } from "@components/Button";
import definePlugin, { makeRange, OptionType } from "@utils/types";
import { findStoreLazy } from "@webpack";
import {
    ChannelStore,
    createRoot,
    FluxDispatcher,
    GuildMemberStore,
    GuildRoleStore,
    GuildStore,
    IconUtils,
    JoinedThreadsStore,
    NavigationRouter,
    React,
    ReactDOM,
    RelationshipStore,
    SelectedChannelStore,
    useCallback,
    useEffect,
    useRef,
    UserGuildSettingsStore,
    UserStore,
    useState,
    WindowStore
} from "@webpack/common";
import type { Root } from "react-dom/client";

import managedStyle from "./styles.css?managed";

type PingKind = "dm" | "mention" | "role" | "everyone";

interface PingBannerItem {
    id: string;
    kind: PingKind;
    badgeLabel: string;
    accentColor?: string;
    sourceIconUrl?: string;
    sourceFallbackText: string;
    sourceTitle: string;
    channelLabel?: string;
    authorName: string;
    authorAvatarUrl: string;
    contentPreview: string;
    isAttachmentOnly: boolean;
    jumpPath?: string;
    durationMs: number;
    exiting?: boolean;
}

interface RawMentionUser {
    id?: string;
    username?: string;
    global_name?: string | null;
}

interface RawMessage {
    id: string;
    channel_id: string;
    guild_id?: string;
    type?: number;
    flags?: number;
    content?: string;
    author?: {
        id: string;
        username: string;
        global_name?: string | null;
        globalName?: string | null;
        discriminator?: string;
        avatar?: string | null;
        bot?: boolean;
    };
    mentions?: Array<RawMentionUser | string>;
    mention_roles?: string[];
    mention_everyone?: boolean;
    attachments?: Array<{ id?: string; filename?: string; flags?: number }>;
    embeds?: Array<{ title?: string; description?: string }>;
    sticker_items?: Array<{ id?: string; name?: string }>;
    stickers?: Array<{ id?: string; name?: string }>;
    message_snapshots?: Array<{ message?: { content?: string; attachments?: unknown[]; embeds?: unknown[] } }>;
    poll?: { question?: { text?: string } };
}

interface MessageCreateEvent {
    type: "MESSAGE_CREATE";
    channelId?: string;
    guildId?: string;
    optimistic?: boolean;
    isPushNotification?: boolean;
    sendMessageOptions?: unknown;
    message?: RawMessage;
}

const FallbackUserGuildSettingsStore = findStoreLazy("UserGuildSettingsStore");

const SUPPRESS_NOTIFICATIONS_FLAG = 1 << 12;
const VOICE_MESSAGE_ATTACHMENT_FLAG = 1 << 13;
const CHAT_MESSAGE_TYPES = new Set([0, 19, 20, 21, 23]);
const ALLOWED_ASSET_HOSTS = new Set(["cdn.discordapp.com", "media.discordapp.net"]);
const SNOWFLAKE_REGEX = /^\d{15,22}$/;
const AVATAR_HASH_REGEX = /^(?:a_)?[0-9a-fA-F]{16,64}$/;
const HEX_COLOR_REGEX = /^#[0-9a-fA-F]{6}$/;
const LOCAL_ASSET_REGEX = /^\/assets\/[a-zA-Z0-9._-]+$/;
// Strip ASCII control characters and Unicode bidirectional override characters from untrusted strings
const UNSAFE_TEXT_CHARS_REGEX = /[\u0000-\u001F\u007F\u202A-\u202E\u2066-\u2069]/g;
const DEFAULT_AVATAR_FALLBACK = "https://cdn.discordapp.com/embed/avatars/0.png";

const MAX_SEEN_IDS = 250;
const MAX_LABEL_CHARS = 80;
const MAX_PREVIEW_CHARS = 320;
const EXIT_ANIMATION_MS = 190;

let containerEl: HTMLDivElement | null = null;
let reactRoot: Root | null = null;
let bannerItems: PingBannerItem[] = [];
let stateListener: ((items: PingBannerItem[]) => void) | null = null;
let testCounter = 0;

const seenMessageIds = new Set<string>();
const trackedTimers = new Set<number>();

function isValidSnowflake(value: unknown): value is string {
    return typeof value === "string" && SNOWFLAKE_REGEX.test(value);
}

function sanitizeHexColor(value: unknown): string | undefined {
    return typeof value === "string" && HEX_COLOR_REGEX.test(value) ? value : undefined;
}

function sanitizeDisplayText(value: unknown, maxLength: number): string {
    if (typeof value !== "string") return "";
    const cleaned = value
        .replace(UNSAFE_TEXT_CHARS_REGEX, " ")
        .replace(/\s+/g, " ")
        .trim();
    if (cleaned.length <= maxLength) return cleaned;
    return `${cleaned.slice(0, maxLength - 1)}…`;
}

/**
 * Only permit Discord-owned HTTPS CDN URLs or local static client assets.
 * Prevents untrusted URLs from triggering external IP-logging requests or unsafe protocols.
 */
function sanitizeDiscordAssetUrl(candidate: unknown): string | undefined {
    if (typeof candidate !== "string" || candidate.length === 0 || candidate.length > 512) {
        return undefined;
    }

    if (candidate.startsWith("/assets/")) {
        return LOCAL_ASSET_REGEX.test(candidate) && !candidate.includes("..") ? candidate : undefined;
    }

    try {
        const parsed = new URL(candidate);
        if (parsed.protocol !== "https:") return undefined;
        if (parsed.username || parsed.password) return undefined;
        if (!ALLOWED_ASSET_HOSTS.has(parsed.hostname)) return undefined;
        if (parsed.pathname.includes("..")) return undefined;
        return parsed.toString();
    } catch {
        return undefined;
    }
}

function buildSafeJumpPath(channelId: string, guildId?: string, messageId?: string): string | undefined {
    if (!isValidSnowflake(channelId)) return undefined;
    if (guildId !== undefined && !isValidSnowflake(guildId)) return undefined;
    if (messageId !== undefined && !isValidSnowflake(messageId)) return undefined;

    const base = guildId ? `/channels/${guildId}/${channelId}` : `/channels/@me/${channelId}`;
    return messageId ? `${base}/${messageId}` : base;
}

function registerTimeout(fn: () => void, ms: number): number {
    const safeDelay = Math.min(Math.max(50, Math.floor(ms) || 50), 120_000);
    const handle = window.setTimeout(() => {
        trackedTimers.delete(handle);
        fn();
    }, safeDelay);
    trackedTimers.add(handle);
    return handle;
}

function clearTrackedTimeout(handle: number | null) {
    if (handle === null) return;
    window.clearTimeout(handle);
    trackedTimers.delete(handle);
}

function clearAllTrackedTimers() {
    for (const handle of trackedTimers) {
        window.clearTimeout(handle);
    }
    trackedTimers.clear();
}

function notifyBannerSubscribers() {
    stateListener?.([...bannerItems]);
}

function pushBanner(item: PingBannerItem) {
    const maxBanners = Math.min(15, Math.max(1, Math.floor(Number(settings.store.maxBanners) || 4)));
    const activeCount = bannerItems.filter(b => !b.exiting).length;

    if (activeCount >= maxBanners) {
        const excess = activeCount - maxBanners + 1;
        let dropped = 0;
        bannerItems = bannerItems.filter(existing => {
            if (!existing.exiting && dropped < excess) {
                dropped++;
                return false;
            }
            return true;
        });
    }

    bannerItems = [...bannerItems, item];
    notifyBannerSubscribers();
}

function dismissBanner(id: string) {
    let foundActive = false;
    bannerItems = bannerItems.map(item => {
        if (item.id === id && !item.exiting) {
            foundActive = true;
            return { ...item, exiting: true };
        }
        return item;
    });

    if (!foundActive) return;
    notifyBannerSubscribers();

    registerTimeout(() => {
        bannerItems = bannerItems.filter(item => item.id !== id);
        notifyBannerSubscribers();
    }, EXIT_ANIMATION_MS);
}

function getMuteStore() {
    return UserGuildSettingsStore ?? FallbackUserGuildSettingsStore;
}

function getGuildAcronym(rawName: string): string {
    const cleaned = sanitizeDisplayText(rawName, MAX_LABEL_CHARS);
    const parts = cleaned.split(/\s+/).filter(Boolean);
    if (parts.length === 0) return "?";
    return parts.slice(0, 2).map(w => w[0]).join("").toUpperCase();
}

function intColorToHex(color?: number | null): string | undefined {
    if (typeof color !== "number" || !Number.isInteger(color) || color <= 0 || color > 0xFFFFFF) {
        return undefined;
    }
    return `#${color.toString(16).padStart(6, "0")}`;
}

function getAuthorDisplayName(author: NonNullable<RawMessage["author"]>, guildId?: string): string {
    if (guildId) {
        const nick = GuildMemberStore?.getNick?.(guildId, author.id);
        if (nick) return sanitizeDisplayText(nick, MAX_LABEL_CHARS) || "Unknown User";
    }
    const storeUser = UserStore?.getUser?.(author.id) as ({ globalName?: string | null; username?: string } | undefined);
    const raw = (
        author.globalName
        ?? author.global_name
        ?? storeUser?.globalName
        ?? RelationshipStore?.getNickname?.(author.id)
        ?? author.username
        ?? storeUser?.username
        ?? "Unknown User"
    );
    return sanitizeDisplayText(raw, MAX_LABEL_CHARS) || "Unknown User";
}

function getAuthorAvatarUrl(author: NonNullable<RawMessage["author"]>, guildId?: string): string {
    if (guildId && isValidSnowflake(guildId) && isValidSnowflake(author.id)) {
        const member = GuildMemberStore?.getMember?.(guildId, author.id);
        if (member?.avatar) {
            const memberAvatar = sanitizeDiscordAssetUrl(IconUtils?.getGuildMemberAvatarURLSimple?.({
                guildId,
                userId: author.id,
                avatar: member.avatar,
                canAnimate: false,
                size: 64
            }));
            if (memberAvatar) return memberAvatar;
        }
    }

    const storeUser = UserStore?.getUser?.(author.id);
    if (storeUser && IconUtils?.getUserAvatarURL) {
        const safeUserAvatar = sanitizeDiscordAssetUrl(IconUtils.getUserAvatarURL(storeUser, false, 64));
        if (safeUserAvatar) return safeUserAvatar;
    }

    if (isValidSnowflake(author.id) && typeof author.avatar === "string" && AVATAR_HASH_REGEX.test(author.avatar)) {
        return `https://cdn.discordapp.com/avatars/${author.id}/${author.avatar}.webp?size=64`;
    }

    if (IconUtils?.getDefaultAvatarURL && isValidSnowflake(author.id)) {
        const safeDefault = sanitizeDiscordAssetUrl(IconUtils.getDefaultAvatarURL(author.id, author.discriminator));
        if (safeDefault) return safeDefault;
    }

    if (isValidSnowflake(author.id)) {
        const fallbackIndex = Number((BigInt(author.id) >> 22n) % 6n);
        return `https://cdn.discordapp.com/embed/avatars/${fallbackIndex}.png`;
    }

    return DEFAULT_AVATAR_FALLBACK;
}

function resolveUserMentionName(userId: string, guildId: string | undefined, mentions?: Array<RawMentionUser | string>): string {
    if (!isValidSnowflake(userId)) return "user";

    if (guildId) {
        const nick = GuildMemberStore?.getNick?.(guildId, userId);
        if (nick) return sanitizeDisplayText(nick, MAX_LABEL_CHARS) || "user";
    }
    const user = UserStore?.getUser?.(userId) as ({ globalName?: string | null; username?: string } | undefined);
    if (user) {
        return sanitizeDisplayText(user.globalName || user.username, MAX_LABEL_CHARS) || "user";
    }
    if (Array.isArray(mentions)) {
        const matched = mentions.find(m => typeof m === "object" && m?.id === userId) as RawMentionUser | undefined;
        if (matched) {
            return sanitizeDisplayText(matched.global_name || matched.username, MAX_LABEL_CHARS) || "user";
        }
    }
    return "user";
}

function formatMessagePreview(message: RawMessage, guildId?: string): { text: string; isAttachmentOnly: boolean } {
    let raw = typeof message.content === "string" ? message.content.slice(0, 2000).trim() : "";

    if (raw) {
        raw = raw
            .replace(/<@!?(\d{15,22})>/g, (_, userId: string) => `@${resolveUserMentionName(userId, guildId, message.mentions)}`)
            .replace(/<@&(\d{15,22})>/g, (_, roleId: string) => {
                const role = guildId ? GuildRoleStore?.getRole?.(guildId, roleId) : undefined;
                const roleName = sanitizeDisplayText(role?.name, MAX_LABEL_CHARS);
                return `@${roleName || "role"}`;
            })
            .replace(/<#(\d{15,22})>/g, (_, chanId: string) => {
                const ch = ChannelStore?.getChannel?.(chanId);
                const chanName = sanitizeDisplayText(ch?.name, MAX_LABEL_CHARS);
                return `#${chanName || "channel"}`;
            })
            .replace(/<a?:([a-zA-Z0-9_~]{1,64}):\d{15,22}>/g, ":$1:")
            .replace(/<t:(\d{1,12})(?::[tTdDfFR])?>/g, (_, sec: string) => {
                const date = new Date(Number(sec) * 1000);
                return Number.isNaN(date.getTime()) ? "" : date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
            });
        raw = sanitizeDisplayText(raw, MAX_PREVIEW_CHARS);
    }

    const extras: string[] = [];
    const attachments = Array.isArray(message.attachments) ? message.attachments : [];
    if (attachments.length > 0) {
        const isVoice = attachments.some(a => ((a?.flags ?? 0) & VOICE_MESSAGE_ATTACHMENT_FLAG) !== 0);
        if (isVoice) {
            extras.push("[Voice Message]");
        } else if (attachments.length === 1) {
            extras.push("[Attachment]");
        } else {
            extras.push(`[${attachments.length} Attachments]`);
        }
    }

    const stickers = Array.isArray(message.sticker_items)
        ? message.sticker_items
        : (Array.isArray(message.stickers) ? message.stickers : []);
    if (stickers.length > 0) {
        const firstName = sanitizeDisplayText(stickers[0]?.name, 40);
        extras.push(firstName ? `[Sticker: ${firstName}]` : "[Sticker]");
    }

    const pollQuestion = sanitizeDisplayText(message.poll?.question?.text, 80);
    if (pollQuestion) {
        extras.push(`[Poll: ${pollQuestion}]`);
    } else if (message.poll) {
        extras.push("[Poll]");
    }

    if (Array.isArray(message.message_snapshots) && message.message_snapshots.length > 0) {
        const forwardedText = sanitizeDisplayText(message.message_snapshots[0]?.message?.content, 160);
        extras.push(forwardedText ? `[Forwarded] ${forwardedText}` : "[Forwarded Message]");
    }

    if (!raw && extras.length === 0 && Array.isArray(message.embeds) && message.embeds.length > 0) {
        const [firstEmbed] = message.embeds;
        const embedSummary = sanitizeDisplayText(firstEmbed?.title || firstEmbed?.description, 160);
        extras.push(embedSummary ? `[Embed] ${embedSummary}` : "[Embed]");
    }

    if (raw && extras.length > 0) {
        return { text: sanitizeDisplayText(`${raw} ${extras.join(" ")}`, MAX_PREVIEW_CHARS), isAttachmentOnly: false };
    }
    if (raw) {
        return { text: raw, isAttachmentOnly: false };
    }
    if (extras.length > 0) {
        return { text: sanitizeDisplayText(extras.join(" "), MAX_PREVIEW_CHARS), isAttachmentOnly: true };
    }
    return { text: "[Message]", isAttachmentOnly: true };
}

function mentionsCurrentUser(message: RawMessage, currentUserId: string): boolean {
    if (!Array.isArray(message.mentions) || message.mentions.length === 0) return false;
    return message.mentions.some(entry =>
        typeof entry === "string" ? entry === currentUserId : entry?.id === currentUserId
    );
}

function findMatchedRole(
    guildId: string,
    currentUserId: string,
    mentionRoles?: string[]
): { name: string; colorHex?: string } | null {
    if (!Array.isArray(mentionRoles) || mentionRoles.length === 0) return null;
    const member = GuildMemberStore?.getMember?.(guildId, currentUserId);
    const userRoles = member?.roles;
    if (!Array.isArray(userRoles) || userRoles.length === 0) return null;

    const userRoleSet = new Set(userRoles);
    for (const roleId of mentionRoles) {
        if (isValidSnowflake(roleId) && userRoleSet.has(roleId)) {
            const role = GuildRoleStore?.getRole?.(guildId, roleId) as ({ name?: string; color?: number; colorString?: string | null } | undefined);
            return {
                name: sanitizeDisplayText(role?.name, 40) || "Role",
                colorHex: sanitizeHexColor(role?.colorString) ?? intColorToHex(role?.color)
            };
        }
    }
    return null;
}

function isChannelOrGuildMuted(guildId: string | undefined, channelId: string, parentChannelId?: string | null): boolean {
    const muteStore = getMuteStore();
    if (!muteStore) return false;

    if (!guildId) {
        return Boolean(muteStore.isChannelMuted?.(null, channelId));
    }

    if (muteStore.isMuted?.(guildId)) return true;
    if (muteStore.isGuildOrCategoryOrChannelMuted?.(guildId, channelId)) return true;
    if (parentChannelId && isValidSnowflake(parentChannelId) && muteStore.isGuildOrCategoryOrChannelMuted?.(guildId, parentChannelId)) {
        return true;
    }
    if (JoinedThreadsStore?.isMuted?.(channelId)) return true;

    return false;
}

function handleMessageCreate(fluxEvent: MessageCreateEvent) {
    if (!fluxEvent || typeof fluxEvent !== "object") return;
    if (fluxEvent.optimistic || fluxEvent.isPushNotification || fluxEvent.sendMessageOptions) return;

    const { message } = fluxEvent;
    if (!message || typeof message !== "object") return;

    const { id: messageId, channel_id: channelId, author } = message;
    if (!isValidSnowflake(messageId) || !isValidSnowflake(channelId) || !author || !isValidSnowflake(author.id)) {
        return;
    }

    if (seenMessageIds.has(messageId)) return;
    seenMessageIds.add(messageId);
    if (seenMessageIds.size > MAX_SEEN_IDS) {
        const oldest = seenMessageIds.values().next().value;
        if (oldest) seenMessageIds.delete(oldest);
    }

    const currentUser = UserStore?.getCurrentUser?.();
    if (!currentUser || !isValidSnowflake(currentUser.id) || author.id === currentUser.id) return;

    if (RelationshipStore?.isBlockedOrIgnored?.(author.id)) return;

    const channel = ChannelStore?.getChannel?.(channelId) as ({
        id: string;
        name?: string;
        type?: number;
        guild_id?: string | null;
        parent_id?: string | null;
        icon?: string | null;
        isPrivate?: () => boolean;
    } | undefined);

    const rawGuildId = message.guild_id || fluxEvent.guildId || channel?.guild_id || undefined;
    const guildId = isValidSnowflake(rawGuildId) ? rawGuildId : undefined;
    const msgType = typeof message.type === "number" ? message.type : 0;

    if (!CHAT_MESSAGE_TYPES.has(msgType) && !mentionsCurrentUser(message, currentUser.id)) {
        return;
    }

    if (settings.store.ignoreCurrentChannel) {
        const selectedChannelId = SelectedChannelStore?.getChannelId?.();
        const windowFocused = WindowStore?.isFocused?.() ?? document.hasFocus();
        if (selectedChannelId === channelId && windowFocused) {
            return;
        }
    }

    const muteStore = getMuteStore();
    if (settings.store.respectMuted) {
        if (((message.flags ?? 0) & SUPPRESS_NOTIFICATIONS_FLAG) !== 0) return;
        if (isChannelOrGuildMuted(guildId, channelId, channel?.parent_id)) return;
    }

    const isPrivateChannel = !guildId && (
        channel?.isPrivate?.()
        ?? (channel?.type === 1 || channel?.type === 3 || !guildId)
    );

    let matchedKind: PingKind | null = null;
    let badgeLabel = "";
    let customAccentColor: string | undefined;

    if (isPrivateChannel) {
        if (settings.store.showDMs) {
            matchedKind = "dm";
            badgeLabel = channel?.type === 3 ? "Group DM" : "DM";
        } else if (settings.store.showMentions && mentionsCurrentUser(message, currentUser.id)) {
            matchedKind = "mention";
            badgeLabel = "Mention";
        }
    } else if (guildId) {
        if (settings.store.showMentions && mentionsCurrentUser(message, currentUser.id)) {
            matchedKind = "mention";
            badgeLabel = msgType === 19 ? "Reply" : "Mention";
        } else if (settings.store.showRoleMentions) {
            const suppressed = settings.store.respectMuted && Boolean(muteStore?.isSuppressRolesEnabled?.(guildId));
            if (!suppressed) {
                const matchedRole = findMatchedRole(guildId, currentUser.id, message.mention_roles);
                if (matchedRole) {
                    matchedKind = "role";
                    badgeLabel = `@${matchedRole.name}`;
                    customAccentColor = matchedRole.colorHex;
                }
            }
        }

        if (!matchedKind && settings.store.showEveryone && message.mention_everyone === true) {
            const suppressed = settings.store.respectMuted && Boolean(muteStore?.isSuppressEveryoneEnabled?.(guildId));
            if (!suppressed) {
                const rawContent = typeof message.content === "string" ? message.content : "";
                matchedKind = "everyone";
                badgeLabel = rawContent.includes("@here") && !rawContent.includes("@everyone")
                    ? "@here"
                    : "@everyone";
            }
        }
    }

    if (!matchedKind) return;

    const guild = guildId ? GuildStore?.getGuild?.(guildId) : undefined;
    let sourceTitle = "Direct Message";
    let channelLabel: string | undefined;
    let sourceIconUrl: string | undefined;
    let sourceFallbackText = "DM";

    if (guildId) {
        sourceTitle = sanitizeDisplayText(guild?.name, MAX_LABEL_CHARS) || "Server";
        const cleanChannelName = sanitizeDisplayText(channel?.name, MAX_LABEL_CHARS) || "channel";
        channelLabel = `#${cleanChannelName}`;
        sourceFallbackText = getGuildAcronym(sourceTitle);
        if (guild?.icon && IconUtils?.getGuildIconURL) {
            sourceIconUrl = sanitizeDiscordAssetUrl(IconUtils.getGuildIconURL({
                id: guild.id,
                icon: guild.icon,
                size: 32,
                canAnimate: false
            }));
        }
    } else if (channel?.type === 3) {
        sourceTitle = sanitizeDisplayText(channel.name, MAX_LABEL_CHARS) || "Group DM";
        sourceFallbackText = getGuildAcronym(sourceTitle);
        if (channel.icon && IconUtils?.getChannelIconURL) {
            sourceIconUrl = sanitizeDiscordAssetUrl(IconUtils.getChannelIconURL({
                id: channel.id,
                icon: channel.icon,
                size: 32
            }));
        }
    }

    const preview = formatMessagePreview(message, guildId);
    const durationSec = Math.min(60, Math.max(1, Number(settings.store.duration) || 5));
    const jumpPath = buildSafeJumpPath(channelId, guildId, messageId);

    pushBanner({
        id: `${messageId}-${Date.now()}`,
        kind: matchedKind,
        badgeLabel,
        accentColor: customAccentColor,
        sourceIconUrl,
        sourceFallbackText,
        sourceTitle,
        channelLabel,
        authorName: getAuthorDisplayName(author, guildId),
        authorAvatarUrl: getAuthorAvatarUrl(author, guildId),
        contentPreview: preview.text,
        isAttachmentOnly: preview.isAttachmentOnly,
        jumpPath,
        durationMs: Math.round(durationSec * 1000)
    });
}

function triggerTestBanner() {
    mountBannerRoot();

    const samples: Array<{
        kind: PingKind;
        badgeLabel: string;
        accentColor?: string;
        sourceTitle: string;
        sourceFallbackText: string;
        channelLabel?: string;
        authorName: string;
        contentPreview: string;
        isAttachmentOnly?: boolean;
    }> = [
        {
            kind: "mention",
            badgeLabel: "Mention",
            sourceTitle: "Vencord Lounge",
            sourceFallbackText: "VL",
            channelLabel: "#general",
            authorName: "Nunny",
            contentPreview: "Hey @you! PingBanners is live—hover to pause, right-click to dismiss, or left-click a real ping to jump straight to it."
        },
        {
            kind: "dm",
            badgeLabel: "DM",
            sourceTitle: "Direct Message",
            sourceFallbackText: "DM",
            authorName: "Wumpus",
            contentPreview: "Are you free for a quick game tonight? [Attachment]"
        },
        {
            kind: "role",
            badgeLabel: "@Squad",
            accentColor: "#2dc770",
            sourceTitle: "Gaming Hub",
            sourceFallbackText: "GH",
            channelLabel: "#lfg-raids",
            authorName: "Raid Leader",
            contentPreview: "@Squad Starting lobby in 5 minutes—grab your loadouts!"
        },
        {
            kind: "everyone",
            badgeLabel: "@here",
            sourceTitle: "Community Announcements",
            sourceFallbackText: "CA",
            channelLabel: "#announcements",
            authorName: "Server Bot",
            contentPreview: "@here Patch notes for the weekend event are now posted."
        }
    ];

    const sample = samples[testCounter % samples.length];
    testCounter++;

    const currentUser = UserStore?.getCurrentUser?.();
    const avatarUrl = (currentUser && IconUtils?.getUserAvatarURL
        ? sanitizeDiscordAssetUrl(IconUtils.getUserAvatarURL(currentUser, false, 64))
        : undefined) ?? DEFAULT_AVATAR_FALLBACK;

    const selectedChannelId = SelectedChannelStore?.getChannelId?.();
    const selectedChannel = selectedChannelId ? ChannelStore?.getChannel?.(selectedChannelId) : undefined;
    const rawSelectedGuildId = selectedChannel?.guild_id ?? undefined;
    const jumpPath = isValidSnowflake(selectedChannelId)
        ? buildSafeJumpPath(selectedChannelId, isValidSnowflake(rawSelectedGuildId) ? rawSelectedGuildId : undefined)
        : undefined;

    const durationSec = Math.min(60, Math.max(1, Number(settings.store.duration) || 5));

    pushBanner({
        id: `test-banner-${Date.now()}-${testCounter}`,
        kind: sample.kind,
        badgeLabel: sample.badgeLabel,
        accentColor: sanitizeHexColor(sample.accentColor),
        sourceFallbackText: sample.sourceFallbackText,
        sourceTitle: sample.sourceTitle,
        channelLabel: sample.channelLabel,
        authorName: sample.authorName,
        authorAvatarUrl: avatarUrl,
        contentPreview: sample.contentPreview,
        isAttachmentOnly: Boolean(sample.isAttachmentOnly),
        jumpPath,
        durationMs: Math.round(durationSec * 1000)
    });
}

function TestBannerSetting() {
    return (
        <div className="vc-ping-banners-settings-test">
            <div className="vc-ping-banners-settings-test-info">
                <span className="vc-ping-banners-settings-test-title">Preview Notification Banner</span>
                <span className="vc-ping-banners-settings-test-desc">
                    Click multiple times to cycle through Mention, DM, Role, and @here banner styles.
                </span>
            </div>
            <Button variant="primary" size="small" onClick={triggerTestBanner}>
                Test Banner
            </Button>
        </div>
    );
}

const settings = definePluginSettings({
    duration: {
        type: OptionType.SLIDER,
        description: "Auto-dismiss duration in seconds (pauses while hovered)",
        markers: makeRange(1, 20, 1),
        default: 5,
        stickToMarkers: false
    },
    maxBanners: {
        type: OptionType.NUMBER,
        description: "Maximum stacked banners displayed at once (drops oldest when exceeded)",
        default: 4,
        min: 1,
        max: 15
    },
    ignoreCurrentChannel: {
        type: OptionType.BOOLEAN,
        description: "Do not show banners for messages in the currently focused channel",
        default: true
    },
    respectMuted: {
        type: OptionType.BOOLEAN,
        description: "Respect Discord's server, category, channel, and thread mute/suppress settings",
        default: true
    },
    showDMs: {
        type: OptionType.BOOLEAN,
        displayName: "Show DMs",
        description: "Show banners for Direct Messages and Group DMs",
        default: true
    },
    showMentions: {
        type: OptionType.BOOLEAN,
        description: "Show banners for direct @user mentions and reply pings",
        default: true
    },
    showRoleMentions: {
        type: OptionType.BOOLEAN,
        description: "Show banners for @role mentions that apply to you",
        default: true
    },
    showEveryone: {
        type: OptionType.BOOLEAN,
        description: "Show banners for @everyone and @here mentions",
        default: false
    },
    testBanner: {
        type: OptionType.COMPONENT,
        component: TestBannerSetting
    }
});

function PingBannerCard({ item }: { item: PingBannerItem }) {
    const remainingRef = useRef<number>(item.durationMs);
    const startedAtRef = useRef<number>(performance.now());
    const timerRef = useRef<number | null>(null);
    const hoveredRef = useRef<boolean>(false);

    const scheduleAutoDismiss = useCallback((delayMs: number) => {
        clearTrackedTimeout(timerRef.current);
        startedAtRef.current = performance.now();
        timerRef.current = registerTimeout(() => {
            timerRef.current = null;
            dismissBanner(item.id);
        }, Math.max(80, delayMs));
    }, [item.id]);

    useEffect(() => {
        if (!item.exiting && !hoveredRef.current) {
            scheduleAutoDismiss(remainingRef.current);
        }
        return () => {
            clearTrackedTimeout(timerRef.current);
            timerRef.current = null;
        };
    }, [item.exiting, scheduleAutoDismiss]);

    const handleMouseEnter = () => {
        if (item.exiting || hoveredRef.current) return;
        hoveredRef.current = true;
        const elapsed = performance.now() - startedAtRef.current;
        remainingRef.current = Math.max(250, remainingRef.current - elapsed);
        clearTrackedTimeout(timerRef.current);
        timerRef.current = null;
    };

    const handleMouseLeave = () => {
        if (!hoveredRef.current) return;
        hoveredRef.current = false;
        if (!item.exiting) {
            scheduleAutoDismiss(remainingRef.current);
        }
    };

    const handleLeftClick = (e: React.MouseEvent<HTMLDivElement>) => {
        e.preventDefault();
        e.stopPropagation();
        if (item.jumpPath && item.jumpPath.startsWith("/channels/")) {
            NavigationRouter.transitionTo(item.jumpPath);
        }
        dismissBanner(item.id);
    };

    const handleRightClick = (e: React.MouseEvent<HTMLDivElement>) => {
        e.preventDefault();
        e.stopPropagation();
        dismissBanner(item.id);
    };

    const handleCloseClick = (e: React.MouseEvent<HTMLButtonElement>) => {
        e.preventDefault();
        e.stopPropagation();
        dismissBanner(item.id);
    };

    const safeAccent = sanitizeHexColor(item.accentColor);
    const customStyle = safeAccent
        ? ({ "--vc-ping-accent": safeAccent } as React.CSSProperties)
        : undefined;

    const cardClassName = [
        "vc-ping-banner",
        `vc-ping-banner-${item.kind}`,
        item.exiting ? "vc-ping-banner-exiting" : ""
    ].filter(Boolean).join(" ");

    return (
        <div
            className={cardClassName}
            style={customStyle}
            role="status"
            aria-live="polite"
            onClick={handleLeftClick}
            onContextMenu={handleRightClick}
            onMouseEnter={handleMouseEnter}
            onMouseLeave={handleMouseLeave}
        >
            <div className="vc-ping-banner-top">
                <div className="vc-ping-banner-context">
                    {item.sourceIconUrl ? (
                        <img className="vc-ping-banner-source-icon" src={item.sourceIconUrl} alt="" referrerPolicy="no-referrer" />
                    ) : (
                        <span className="vc-ping-banner-source-fallback">{item.sourceFallbackText}</span>
                    )}
                    <div className="vc-ping-banner-location">
                        <span className="vc-ping-banner-guild">{item.sourceTitle}</span>
                        {item.channelLabel && (
                            <>
                                <span className="vc-ping-banner-sep">•</span>
                                <span className="vc-ping-banner-channel">{item.channelLabel}</span>
                            </>
                        )}
                    </div>
                </div>
                <span className="vc-ping-banner-badge">{item.badgeLabel}</span>
                <button
                    type="button"
                    className="vc-ping-banner-close"
                    aria-label="Dismiss notification"
                    onClick={handleCloseClick}
                >
                    <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true">
                        <path
                            fill="currentColor"
                            d="M18.4 4L12 10.4L5.6 4L4 5.6L10.4 12L4 18.4L5.6 20L12 13.6L18.4 20L20 18.4L13.6 12L20 5.6L18.4 4Z"
                        />
                    </svg>
                </button>
            </div>

            <div className="vc-ping-banner-body">
                <img className="vc-ping-banner-avatar" src={item.authorAvatarUrl} alt="" referrerPolicy="no-referrer" />
                <div className="vc-ping-banner-message-wrap">
                    <div className="vc-ping-banner-author">{item.authorName}</div>
                    <div
                        className={
                            item.isAttachmentOnly
                                ? "vc-ping-banner-content vc-ping-banner-content-muted"
                                : "vc-ping-banner-content"
                        }
                    >
                        {item.contentPreview}
                    </div>
                </div>
            </div>

            <div
                className="vc-ping-banner-progress"
                style={{ animationDuration: `${item.durationMs}ms` }}
            />
        </div>
    );
}

function PingBannerHost() {
    const [items, setItems] = useState<PingBannerItem[]>(() => [...bannerItems]);

    useEffect(() => {
        stateListener = setItems;
        setItems([...bannerItems]);
        return () => {
            if (stateListener === setItems) {
                stateListener = null;
            }
        };
    }, []);

    if (items.length === 0) return null;

    const content = items.map(item => <PingBannerCard key={item.id} item={item} />);
    if (containerEl && ReactDOM?.createPortal) {
        return ReactDOM.createPortal(content, containerEl);
    }
    return <>{content}</>;
}

function mountBannerRoot() {
    if (!containerEl) {
        const existing = document.getElementById("vc-ping-banners-root") as HTMLDivElement | null;
        containerEl = existing ?? document.createElement("div");
        containerEl.id = "vc-ping-banners-root";
        if (!containerEl.isConnected) {
            document.body.appendChild(containerEl);
        }
    }

    if (!reactRoot) {
        reactRoot = createRoot(containerEl);
        reactRoot.render(<PingBannerHost />);
    }
}

function unmountBannerRoot() {
    clearAllTrackedTimers();
    bannerItems = [];
    stateListener = null;

    if (reactRoot) {
        try {
            reactRoot.unmount();
        } catch {
            // Ignore unmount errors during shutdown
        }
        reactRoot = null;
    }

    if (containerEl) {
        containerEl.remove();
        containerEl = null;
    }

    seenMessageIds.clear();
}

export default definePlugin({
    name: "PingBanners",
    description: "Displays lightweight, non-intrusive top-right banners on DMs and mentions with click-to-jump navigation.",
    authors: [{ name: "Nunny", id: 343746920961015808n }],
    managedStyle,
    settings,
    flux: {
        MESSAGE_CREATE(fluxEvent: MessageCreateEvent) {
            if (!FluxDispatcher) return;
            handleMessageCreate(fluxEvent);
        }
    },

    start() {
        mountBannerRoot();
    },

    stop() {
        unmountBannerRoot();
    }
});
