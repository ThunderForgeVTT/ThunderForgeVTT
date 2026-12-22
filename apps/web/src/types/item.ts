import type { ActorPermissionLevel, LoreLinkSourceRecord } from "@/types/actor";
import type { AiAssistedTagData } from "@thunderforge/ui/ai-assisted-label.ts";

export type { ActorPermissionLevel };

export type ItemEffectType = "HEAL" | "DAMAGE" | "MODIFIER" | "ATTACK_ROLL";
export type ItemEffectTrigger = "ON_USE" | "PASSIVE";

export type ItemEffectRecord = {
  id: string;
  itemId: string;
  effectType: ItemEffectType;
  formula: string;
  target: string;
  triggerKind: ItemEffectTrigger | null;
  sortOrder: number;
  /** Spec 126: a damage effect's type; null when none is set. */
  damageType?: string | null;
};

export type WorldItemRecord = {
  /** Spec 107: on the detail read only. */
  aiAssisted?: AiAssistedTagData | null;
  id: string;
  worldId: string;
  name: string;
  description: string | null;
  /** Spec 105: rendered for this reader; only the single-item read asks. */
  descriptionHtml?: string | null;
  /** Spec 105: characters the reader may see who carry it. */
  carriedBy?: { kind: string; id: string; title: string; href: string }[];
  iconAssetId: string | null;
  effects: ItemEffectRecord[];
  myPermissionLevel: ActorPermissionLevel;
  moderated: boolean;
  moderationCaseId: string | null;
  createdAt: string;
  updatedAt: string;
  linkedFromLore: LoreLinkSourceRecord[];
};

export type ItemPermissionRecord = {
  itemId: string;
  userId: string;
  level: ActorPermissionLevel;
  updatedAt: string;
};
