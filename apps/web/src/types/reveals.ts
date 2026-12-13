/** Spec 105 US4: what the Game Master has shown players. */
export type RevealTarget =
  | "ACTOR"
  | "LORE_ENTRY"
  // Spec 106: an objective, or one of its sub-tasks on its own.
  | "OBJECTIVE"
  | "OBJECTIVE_TASK";

export interface RevealRecord {
  id: string;
  targetKind: RevealTarget;
  targetId: string;
  /** The character it was shown to; absent for the whole party. */
  toActorId: string | null;
  toActorLabel: string | null;
  createdAt: string;
}

export interface KnowledgeRecord {
  met: { id: string; label: string }[];
  knows: { id: string; title: string }[];
  /** Shown to this character alone. */
  secretIds: string[];
}
