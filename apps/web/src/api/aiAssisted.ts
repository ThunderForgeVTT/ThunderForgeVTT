/**
 * Spec 107 FR-013: the `aiAssisted` selection, shared by every detail query
 * that shows the tag. Its shape is `AiAssistedTagData` from
 * `@thunderforge/ui/ai-assisted-label.ts`.
 */
export const AI_ASSISTED_FIELDS = `
  aiAssisted {
    client
    lastClient
    assistedFor { id displayName }
    editedBy { id displayName }
    firstAt
  }
`;
