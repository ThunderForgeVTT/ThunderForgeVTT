import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Dialog } from "./Dialog.tsx";

/** Open, as ClearShapesDialog raises it: a question, a warning, two actions. */
export const fixtures: Fixtures = {
  Dialog: {
    ordinary: () => (
      <Dialog
        open
        trigger={
          <Button variant="secondary" icon="trash">
            Clear all shapes
          </Button>
        }
        title="Clear every drawing on The Crypt?"
        description="Every drawing on every level of this scene is deleted for everyone, the players' drawings too. This cannot be undone."
        footer={
          <>
            <Button variant="ghost">Keep them</Button>
            <Button variant="danger" icon="trash">
              Clear all shapes
            </Button>
          </>
        }
      >
        <p className="text-sm">12 drawings on 3 levels.</p>
      </Dialog>
    ),
    stress: () => (
      <Dialog
        open
        trigger={
          <Button variant="secondary" icon="trash">
            {stressName("dialog-wrapper-trigger")}
          </Button>
        }
        title={`Clear every drawing on ${LONG_TOKEN.slice(0, 84)}?`}
        description={stressName("dialog-wrapper-description")}
        footer={
          <>
            <Button variant="ghost">
              {stressName("dialog-wrapper-cancel")}
            </Button>
            <Button variant="danger" icon="trash">
              {LONG_TOKEN.slice(0, 60)}
            </Button>
          </>
        }
      >
        <p className="text-sm">{stressText("dialog-wrapper-body")}</p>
      </Dialog>
    ),
    container: 300,
  },
};
