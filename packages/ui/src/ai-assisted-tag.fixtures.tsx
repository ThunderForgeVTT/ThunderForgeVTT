import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { AiAssistedTag } from "./ai-assisted-tag.tsx";

const GM = { id: "gm", displayName: "Mira Vell" };
const PLAYER = { id: "p1", displayName: "Tobin" };

export const fixtures: Fixtures = {
  AiAssistedTag: {
    // As a lore page shows it: written for the GM, then one edited by hand.
    ordinary: () => (
      <div className="flex flex-wrap gap-2">
        <AiAssistedTag
          tag={{
            client: "Claude",
            assistedFor: GM,
            editedBy: [],
            firstAt: "2026-12-14T10:00:00Z",
          }}
        />
        <AiAssistedTag
          tag={{
            client: "Claude",
            assistedFor: GM,
            editedBy: [PLAYER],
            firstAt: "2026-12-14T10:00:00Z",
          }}
        />
      </div>
    ),
    // A client names itself and a person's name is their own: both may be
    // long and unbroken, and the badge must wrap inside its container.
    stress: () => (
      <div className="flex flex-col gap-2">
        <AiAssistedTag
          tag={{
            client: LONG_TOKEN,
            assistedFor: { id: "x", displayName: stressName("person") },
            editedBy: [],
            firstAt: "2026-12-14T10:00:00Z",
          }}
        />
        <AiAssistedTag
          tag={{
            client: "Claude",
            lastClient: stressName("client"),
            assistedFor: null,
            editedBy: [{ id: "y", displayName: LONG_TOKEN }],
            firstAt: "2026-12-14T10:00:00Z",
          }}
        />
      </div>
    ),
    container: 240,
  },
};
