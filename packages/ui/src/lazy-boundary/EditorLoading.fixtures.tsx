import { LONG_TOKEN, stressText } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { EditorLoading } from "./EditorLoading.tsx";

const NOTE = `# The Ashen Vale

The party reached the lantern gate at dusk.

- Rook owes the ferryman two silver
- The marsh road floods at high tide`;

export const fixtures: Fixtures = {
  // Where the lore editor will be, holding the entry it will edit.
  EditorLoading: {
    ordinary: () => <EditorLoading value={NOTE} />,
    stress: () => (
      <EditorLoading
        value={`# ${LONG_TOKEN}\n\n${stressText("editor-loading")}\n\n${stressText("editor-loading-2")}`}
      />
    ),
    // A new entry: nothing written yet.
    empty: () => <EditorLoading value="" />,
    container: 300,
  },
};
