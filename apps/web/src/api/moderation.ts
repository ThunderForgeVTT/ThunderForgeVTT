import { postGraphQL } from "@/api/graphqlClient";
import type {
  ModerationActionType,
  ModerationCasePicture,
  ModerationCaseRecord,
  SubmitCounterNoticeInput,
  SubmitTakedownNoticeInput,
} from "@/types/moderation";

// `/api/graphql` sits behind a router-level auth gate, so the one mutation
// that must be reachable by an anonymous rights holder (FR-002) is served
// from a separate, unauthenticated route. See `graphql_public_handler` in
// `crates/thunderforge-server/src/main.rs`.
const GRAPHQL_PUBLIC_ENDPOINT = "/api/graphql/public";

const MODERATION_ACTION_FIELDS = `
  id
  caseId
  actionType
  entityType
  entityId
  worldId
  validityResult
  missingElements
  restorationDueAt
  createdAt
`;

const MODERATION_CASE_FIELDS = `
  caseId
  entityType
  entityId
  worldId
  currentStatus
  events {
    ${MODERATION_ACTION_FIELDS}
  }
`;

type SubmitTakedownNoticeMutation = {
  submitTakedownNotice: ModerationCaseRecord;
};

/** Public — no login required (FR-002). */
export function submitTakedownNotice(
  input: SubmitTakedownNoticeInput,
): Promise<ModerationCaseRecord> {
  return postGraphQL<SubmitTakedownNoticeMutation>(
    `
      mutation SubmitTakedownNotice($input: SubmitTakedownNoticeInput!) {
        submitTakedownNotice(input: $input) {
          ${MODERATION_CASE_FIELDS}
        }
      }
    `,
    { input },
    { endpoint: GRAPHQL_PUBLIC_ENDPOINT },
  ).then((data) => data.submitTakedownNotice);
}

type SubmitCounterNoticeMutation = {
  submitCounterNotice: ModerationCaseRecord;
};

export function submitCounterNotice(
  input: SubmitCounterNoticeInput,
): Promise<ModerationCaseRecord> {
  return postGraphQL<SubmitCounterNoticeMutation>(
    `
      mutation SubmitCounterNotice($input: SubmitCounterNoticeInput!) {
        submitCounterNotice(input: $input) {
          ${MODERATION_CASE_FIELDS}
        }
      }
    `,
    { input },
  ).then((data) => data.submitCounterNotice);
}

type ResolveModerationCaseMutation = {
  resolveModerationCase: ModerationCaseRecord;
};

/** Compliance-staff-only. */
export function resolveModerationCase(
  caseId: string,
  resolution: ModerationActionType,
): Promise<ModerationCaseRecord> {
  return postGraphQL<ResolveModerationCaseMutation>(
    `
      mutation ResolveModerationCase($caseId: UUID!, $resolution: ModerationActionType!) {
        resolveModerationCase(caseId: $caseId, resolution: $resolution) {
          ${MODERATION_CASE_FIELDS}
        }
      }
    `,
    { caseId, resolution },
  ).then((data) => data.resolveModerationCase);
}

type ModerationHistoryQuery = {
  moderationHistoryForAccount: ModerationCaseRecord[];
};

/** Compliance-staff-only. */
export function getModerationHistoryForAccount(
  accountId: string,
): Promise<ModerationCaseRecord[]> {
  return postGraphQL<ModerationHistoryQuery>(
    `
      query ModerationHistoryForAccount($accountId: UUID!) {
        moderationHistoryForAccount(accountId: $accountId) {
          ${MODERATION_CASE_FIELDS}
        }
      }
    `,
    { accountId },
  ).then((data) => data.moderationHistoryForAccount);
}

type ModerationCaseQuery = {
  moderationCase: ModerationCaseRecord | null;
};

/**
 * Compliance-staff-only. One case, by the reference the claimant was given —
 * which is what a person handling a notice actually has in hand.
 */
export function getModerationCase(
  caseId: string,
): Promise<ModerationCaseRecord | null> {
  return postGraphQL<ModerationCaseQuery>(
    `
      query ModerationCase($caseId: UUID!) {
        moderationCase(caseId: $caseId) {
          ${MODERATION_CASE_FIELDS}
        }
      }
    `,
    { caseId },
  ).then((data) => data.moderationCase);
}

/** Compliance-staff-only: what was painted from a case's reference picture. */
export function getModerationCasePictures(
  caseId: string,
): Promise<ModerationCasePicture[]> {
  return postGraphQL<{ moderationCasePictures: ModerationCasePicture[] }>(
    `
      query ModerationCasePictures($caseId: UUID!) {
        moderationCasePictures(caseId: $caseId) {
          worldId
          targetKind
          targetId
          assetId
          url
          createdAt
        }
      }
    `,
    { caseId },
  ).then((data) => data.moderationCasePictures);
}

type RepeatInfringerFlagsQuery = {
  repeatInfringerFlags: string[];
};

/** Compliance-staff-only. */
export function getRepeatInfringerFlags(): Promise<string[]> {
  return postGraphQL<RepeatInfringerFlagsQuery>(
    `
      query RepeatInfringerFlags {
        repeatInfringerFlags
      }
    `,
  ).then((data) => data.repeatInfringerFlags);
}
