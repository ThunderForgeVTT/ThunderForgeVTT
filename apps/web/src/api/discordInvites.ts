/**
 * Spec 123 US4 and US5: inviting members of a world's Discord server, the
 * roles that limit who may be invited, and what happens when a member loses
 * the role they joined through. Membership administration: the app and
 * Discord only, never an assistant (FR-071). The role-loss choice is the
 * exception: it is a tool too.
 */

import { postGraphQL } from "@/api/graphqlClient";
import type { WorldDiscordConnection } from "@/api/discord";

export type DiscordRoleGrant = "PLAYER" | "TRUSTED_PLAYER";
export type DiscordRoleLossChoice = "TELL" | "REMOVE" | "NOTHING";

export const GRANT_LABEL: Record<DiscordRoleGrant, string> = {
  PLAYER: "Player",
  TRUSTED_PLAYER: "Trusted Player",
};

export interface DiscordRoleLimit {
  roleId: string;
  roleName: string | null;
  missing: boolean;
  grants: DiscordRoleGrant;
  selfJoin: boolean;
}

export interface DiscordRoleLimits {
  worldId: string;
  limits: DiscordRoleLimit[];
  roles: { id: string; name: string }[];
}

export interface DiscordGuildMember {
  discordUserId: string;
  displayName: string;
  inWorld: boolean;
}

export interface DiscordInviteSent {
  id: string;
  discordUserId: string;
  memberName: string | null;
  offeredActorId: string | null;
  offeredActorName: string | null;
  role: DiscordRoleGrant;
  state: "sent" | "undeliverable" | "used" | "revoked" | "expired";
  expiresAt: string;
  createdAt: string;
  usedBy: string | null;
  usedByUserId: string | null;
  viaRoleId: string | null;
  roleLostAt: string | null;
  roleLoss: "told" | "removed" | "dismissed" | null;
  stillMember: boolean;
}

export interface DiscordInvitePreview {
  worldId: string;
  worldName: string;
  invitedBy: string | null;
  offeredActorId: string | null;
  offeredActorName: string | null;
  role: DiscordRoleGrant;
  state: "usable" | "used" | "revoked" | "expired";
  alreadyMember: boolean;
}

export interface DiscordInviteJoined {
  worldId: string;
  role: DiscordRoleGrant;
  offeredActorId: string | null;
  discordLinked: boolean;
  linkOffered: boolean;
}

const LIMITS =
  "worldId limits { roleId roleName missing grants selfJoin } roles { id name }";
const SENT = `id discordUserId memberName offeredActorId offeredActorName role state
  expiresAt createdAt usedBy usedByUserId viaRoleId roleLostAt roleLoss stillMember`;

export async function fetchDiscordRoleLimits(
  worldId: string,
): Promise<DiscordRoleLimits> {
  const data = await postGraphQL<{ discordRoleLimits: DiscordRoleLimits }>(
    `query DiscordRoleLimits($worldId: UUID!) {
      discordRoleLimits(worldId: $worldId) { ${LIMITS} }
    }`,
    { worldId },
  );
  return data.discordRoleLimits;
}

export async function setDiscordRoleLimit(
  worldId: string,
  roleId: string,
  grants: DiscordRoleGrant,
  selfJoin: boolean,
): Promise<DiscordRoleLimits> {
  const data = await postGraphQL<{ setDiscordRoleLimit: DiscordRoleLimits }>(
    `mutation SetDiscordRoleLimit($worldId: UUID!, $roleId: String!, $grants: DiscordRoleGrant!, $selfJoin: Boolean!) {
      setDiscordRoleLimit(worldId: $worldId, roleId: $roleId, grants: $grants, selfJoin: $selfJoin) { ${LIMITS} }
    }`,
    { worldId, roleId, grants, selfJoin },
  );
  return data.setDiscordRoleLimit;
}

export async function clearDiscordRoleLimit(
  worldId: string,
  roleId: string,
): Promise<DiscordRoleLimits> {
  const data = await postGraphQL<{ clearDiscordRoleLimit: DiscordRoleLimits }>(
    `mutation ClearDiscordRoleLimit($worldId: UUID!, $roleId: String!) {
      clearDiscordRoleLimit(worldId: $worldId, roleId: $roleId) { ${LIMITS} }
    }`,
    { worldId, roleId },
  );
  return data.clearDiscordRoleLimit;
}

export async function setDiscordRoleLossChoice(
  worldId: string,
  choice: DiscordRoleLossChoice,
): Promise<WorldDiscordConnection> {
  const data = await postGraphQL<{
    setDiscordRoleLossChoice: WorldDiscordConnection;
  }>(
    `mutation SetDiscordRoleLossChoice($worldId: UUID!, $choice: DiscordRoleLossChoice!) {
      setDiscordRoleLossChoice(worldId: $worldId, choice: $choice) {
        worldId registration { roleLoss }
      }
    }`,
    { worldId, choice },
  );
  return data.setDiscordRoleLossChoice;
}

export async function dismissDiscordRoleLoss(
  inviteId: string,
): Promise<boolean> {
  const data = await postGraphQL<{ dismissDiscordRoleLoss: boolean }>(
    `mutation DismissDiscordRoleLoss($inviteId: UUID!) {
      dismissDiscordRoleLoss(inviteId: $inviteId)
    }`,
    { inviteId },
  );
  return data.dismissDiscordRoleLoss;
}

export async function fetchDiscordGuildMembers(
  worldId: string,
  search: string | null,
): Promise<DiscordGuildMember[]> {
  const data = await postGraphQL<{
    discordGuildMembers: DiscordGuildMember[];
  }>(
    `query DiscordGuildMembers($worldId: UUID!, $search: String) {
      discordGuildMembers(worldId: $worldId, search: $search) { discordUserId displayName inWorld }
    }`,
    { worldId, search },
  );
  return data.discordGuildMembers;
}

export async function fetchDiscordInvites(
  worldId: string,
): Promise<DiscordInviteSent[]> {
  const data = await postGraphQL<{ discordInvites: DiscordInviteSent[] }>(
    `query DiscordInvites($worldId: UUID!) {
      discordInvites(worldId: $worldId) { ${SENT} }
    }`,
    { worldId },
  );
  return data.discordInvites;
}

export async function sendDiscordInvite(input: {
  worldId: string;
  discordUserId: string;
  offeredActorId: string | null;
  trusted: boolean;
  expiresInHours: number | null;
}): Promise<{ invite: DiscordInviteSent; link: string }> {
  const data = await postGraphQL<{
    sendDiscordInvite: { invite: DiscordInviteSent; link: string };
  }>(
    `mutation SendDiscordInvite($worldId: UUID!, $discordUserId: String!, $offeredActorId: UUID, $trusted: Boolean!, $expiresInHours: Int) {
      sendDiscordInvite(worldId: $worldId, discordUserId: $discordUserId, offeredActorId: $offeredActorId, trusted: $trusted, expiresInHours: $expiresInHours) {
        link invite { ${SENT} }
      }
    }`,
    input,
  );
  return data.sendDiscordInvite;
}

export async function revokeDiscordInvite(inviteId: string): Promise<boolean> {
  const data = await postGraphQL<{ revokeDiscordInvite: boolean }>(
    `mutation RevokeDiscordInvite($inviteId: UUID!) {
      revokeDiscordInvite(inviteId: $inviteId)
    }`,
    { inviteId },
  );
  return data.revokeDiscordInvite;
}

export async function fetchDiscordInvite(
  token: string,
): Promise<DiscordInvitePreview> {
  const data = await postGraphQL<{ discordInvite: DiscordInvitePreview }>(
    `query DiscordInvite($token: String!) {
      discordInvite(token: $token) {
        worldId worldName invitedBy offeredActorId offeredActorName role state alreadyMember
      }
    }`,
    { token },
  );
  return data.discordInvite;
}

export async function joinWithDiscordInvite(
  token: string,
): Promise<DiscordInviteJoined> {
  const data = await postGraphQL<{
    joinWithDiscordInvite: DiscordInviteJoined;
  }>(
    `mutation JoinWithDiscordInvite($token: String!) {
      joinWithDiscordInvite(token: $token) {
        worldId role offeredActorId discordLinked linkOffered
      }
    }`,
    { token },
  );
  return data.joinWithDiscordInvite;
}

/** Where the claim screen goes after joining: the offered character first. */
export function afterJoining(joined: DiscordInviteJoined): string {
  return joined.offeredActorId
    ? `/world/${joined.worldId}/actor-select?offered=${joined.offeredActorId}`
    : `/world/${joined.worldId}`;
}

/** A link as the server gave it, whole for copying (a path when the
 * instance's public address is not set). */
export function wholeLink(link: string): string {
  return link.startsWith("/") ? `${window.location.origin}${link}` : link;
}
