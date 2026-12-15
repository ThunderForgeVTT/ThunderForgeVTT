/**
 * Spec 107 in the demo: no assistant ever connects to a world that lives in
 * this browser, so the visitor has none connected and nothing in the demo
 * carries the AI-assisted mark (an entity's `aiAssisted` is simply absent,
 * which reads as null). The world's assistant capabilities read as the
 * server's defaults; changing them is not part of the demo.
 */
type Handler = (args: Record<string, unknown>) => unknown;

/** `WorldAssistantCapabilities` at the server's defaults (FR-027). */
export const DEFAULT_ASSISTANT_CAPABILITIES = {
  playersConnect: false,
  playersWrite: false,
  gameMastersConnect: true,
  gmCharacterWrite: false,
  updatedBy: null,
  updatedAt: null,
} as const;

export const assistantQueries: Record<string, Handler> = {
  myAssistantConnections: () => [],
};
