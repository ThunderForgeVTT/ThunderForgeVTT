import { postGraphQL } from "@/api/graphqlClient";

/** Spec 115 US1: what the admin overview says first. */

export type AttentionKind =
  | "CAPABILITY_GAP"
  | "MODERATION_DEADLINE"
  | "LEGAL_ENQUIRY"
  | "FEEDBACK_UNSENT"
  | "MAIL_UNDELIVERED";

export interface AttentionItem {
  kind: AttentionKind | (string & {});
  count: number;
  earliestDeadline: string | null;
  sentence: string;
  section: string;
  anchor: string | null;
}

export type HealthState = "OK" | "FAILING" | "OFF" | "TIMED_OUT";

export interface HealthPart {
  part: "DATABASE" | "STORAGE" | "MAIL" | "TELEMETRY" | (string & {});
  state: HealthState | (string & {});
  checkedAt: string;
  sentence: string;
}

export async function fetchAdminAttention(): Promise<AttentionItem[]> {
  const data = await postGraphQL<{ adminAttention: AttentionItem[] }>(
    `query AdminAttention {
      adminAttention { kind count earliestDeadline sentence section anchor }
    }`,
  );
  return data.adminAttention;
}

export async function fetchAdminHealth(): Promise<HealthPart[]> {
  const data = await postGraphQL<{ adminHealth: HealthPart[] }>(
    `query AdminHealth { adminHealth { part state checkedAt sentence } }`,
  );
  return data.adminHealth;
}
