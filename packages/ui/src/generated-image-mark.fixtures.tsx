import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { GeneratedImageMark } from "./generated-image-mark.tsx";

const RECORD = {
  prompt: "A weathered ranger in a green cloak, soft morning light",
  negativePrompt: "text, watermark",
  modelLabel: "FLUX.1 [schnell] fp8",
  seed: 4242,
  width: 832,
  height: 1216,
  requestedByName: "Mira Vell",
  assistantClient: null,
  createdAt: "2026-12-17T10:00:00Z",
};

export const fixtures: Fixtures = {
  GeneratedImageMark: {
    // A player's mark, and the Game Master's with its record.
    ordinary: () => (
      <div className="flex flex-wrap gap-2">
        <GeneratedImageMark />
        <GeneratedImageMark generation={RECORD} onGenerateAgain={() => {}} />
        <GeneratedImageMark
          generation={{ ...RECORD, negativePromptUsed: false }}
        />
      </div>
    ),
    // A requester's name and a client's are their own, and may be long.
    stress: () => (
      <div className="flex flex-col gap-2">
        <GeneratedImageMark
          generation={{
            ...RECORD,
            prompt: LONG_TOKEN,
            requestedByName: stressName("person"),
            assistantClient: stressName("client"),
            modelLabel: LONG_TOKEN,
          }}
        />
      </div>
    ),
    container: 240,
  },
};
