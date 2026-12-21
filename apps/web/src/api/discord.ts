/**
 * Spec 123: Discord. A person's own link (US6), the companion's state for
 * the operator (US1), and a world's registration in a Discord server for its
 * Game Master (US2).
 *
 * Linking is Discord's own consent screen: the page navigates to
 * {@link DISCORD_LINK_START} and Discord returns the person to their
 * Connections page with `?discord=<word>#discord`.
 */

import { postGraphQL } from "@/api/graphqlClient";

/** Where linking starts (a full navigation, not a fetch). */
export const DISCORD_LINK_START = "/api/settings/connections/discord/link";

export interface DiscordLink {
  discordUserId: string;
  displayName: string;
  linkedAt: string;
}

export interface DiscordCompanionStatus {
  connected: boolean;
  lastSeenAt: string | null;
  offlineSince: string | null;
  applicationName: string | null;
  serverCount: number;
  servers: { id: string; name: string }[];
  errors: { scope: string; reason: string }[];
  installUrl: string | null;
  linkConfigured: boolean;
}

export interface DiscordPostChoices {
  rolls: boolean;
  sessions: boolean;
  recaps: boolean;
  joins: boolean;
}

export interface DiscordRegistration {
  guildId: string;
  serverName: string | null;
  channelId: string;
  channelName: string | null;
  registeredAt: string;
  registeredBy: string | null;
  broken: boolean;
  brokenReason: string | null;
  postChoices: DiscordPostChoices;
  roleLoss: string;
}

export interface DiscordChannel {
  id: string;
  name: string;
  taken: boolean;
}

export interface DiscordServer {
  guildId: string;
  installed: boolean;
  name: string | null;
  channels: DiscordChannel[];
  youAreMember: boolean;
  registrationsOpen: boolean;
  installUrl: string | null;
}

export interface WorldDiscordConnection {
  worldId: string;
  companionConnected: boolean;
  companionOfflineSince: string | null;
  linked: boolean;
  registration: DiscordRegistration | null;
  lastUnregistered: {
    guildId: string;
    at: string;
    byServerAdministrator: boolean;
  } | null;
  server: DiscordServer | null;
}

/** A Discord id (a snowflake): 17 to 20 digits. */
export function isDiscordId(text: string): boolean {
  return /^\d{17,20}$/.test(text.trim());
}

/** What `?discord=<word>` on the account's Connections page means. */
export function linkResultMessage(word: string | null): string | null {
  switch (word) {
    case "linked":
      return "Your Discord account is linked.";
    case "taken":
      return "That Discord account is already linked to another ThunderForge account.";
    case "refused":
      return "Discord did not link your account: you cancelled on Discord's screen.";
    case "expired":
      return "That link attempt expired. Please try again.";
    case "off":
      return "Discord is switched off on this server.";
    case "unconfigured":
      return "This server's Discord application is not set up yet. Ask its administrator.";
    case "failed":
      return "Discord could not be reached. Please try again.";
    default:
      return null;
  }
}

const LINK = "discordUserId displayName linkedAt";

export async function fetchMyDiscordLink(): Promise<DiscordLink | null> {
  const data = await postGraphQL<{ myDiscordLink: DiscordLink | null }>(
    `query MyDiscordLink { myDiscordLink { ${LINK} } }`,
  );
  return data.myDiscordLink;
}

export async function unlinkDiscord(): Promise<boolean> {
  const data = await postGraphQL<{ unlinkDiscord: boolean }>(
    `mutation UnlinkDiscord { unlinkDiscord }`,
  );
  return data.unlinkDiscord;
}

export async function fetchDiscordCompanion(): Promise<DiscordCompanionStatus> {
  const data = await postGraphQL<{ discordCompanion: DiscordCompanionStatus }>(
    `query DiscordCompanion {
      discordCompanion {
        connected lastSeenAt offlineSince applicationName serverCount
        servers { id name }
        errors { scope reason }
        installUrl linkConfigured
      }
    }`,
  );
  return data.discordCompanion;
}

const CONNECTION = `
  worldId companionConnected companionOfflineSince linked
  registration {
    guildId serverName channelId channelName registeredAt registeredBy
    broken brokenReason roleLoss
    postChoices { rolls sessions recaps joins }
  }
  lastUnregistered { guildId at byServerAdministrator }
  server {
    guildId installed name youAreMember registrationsOpen installUrl
    channels { id name taken }
  }
`;

export async function fetchWorldDiscordConnection(
  worldId: string,
  guildId: string | null,
): Promise<WorldDiscordConnection> {
  const data = await postGraphQL<{
    worldDiscordConnection: WorldDiscordConnection;
  }>(
    `query WorldDiscordConnection($worldId: UUID!, $guildId: String) {
      worldDiscordConnection(worldId: $worldId, guildId: $guildId) { ${CONNECTION} }
    }`,
    { worldId, guildId },
  );
  return data.worldDiscordConnection;
}

export async function registerDiscordServer(
  worldId: string,
  guildId: string,
  channelId: string,
): Promise<WorldDiscordConnection> {
  const data = await postGraphQL<{
    registerDiscordServer: WorldDiscordConnection;
  }>(
    `mutation RegisterDiscordServer($worldId: UUID!, $guildId: String!, $channelId: String!) {
      registerDiscordServer(worldId: $worldId, guildId: $guildId, channelId: $channelId) { ${CONNECTION} }
    }`,
    { worldId, guildId, channelId },
  );
  return data.registerDiscordServer;
}

export async function unregisterDiscordServer(
  worldId: string,
): Promise<WorldDiscordConnection> {
  const data = await postGraphQL<{
    unregisterDiscordServer: WorldDiscordConnection;
  }>(
    `mutation UnregisterDiscordServer($worldId: UUID!) {
      unregisterDiscordServer(worldId: $worldId) { ${CONNECTION} }
    }`,
    { worldId },
  );
  return data.unregisterDiscordServer;
}
