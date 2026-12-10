import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Button } from "./button/Button.tsx";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "./dialog.tsx";

/**
 * Open, as a confirmation the app raises (PlayPauseDialogs, QuickNpcDialog):
 * a title and description, a body, and a footer of actions.
 */
export const fixtures: Fixtures = {
  Dialog: {
    ordinary: () => (
      <Dialog defaultOpen>
        <DialogTrigger asChild>
          <Button variant="secondary">Pause play</Button>
        </DialogTrigger>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Pause play in Ashen Vale?</DialogTitle>
            <DialogDescription>
              Players keep their seats but cannot move tokens or roll until you
              resume.
            </DialogDescription>
          </DialogHeader>
          <p>The pause is shown to everyone at the table.</p>
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="ghost">Cancel</Button>
            </DialogClose>
            <Button variant="danger">Pause play</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    ),
    // A title that will not break, prose with a 200-character token, and
    // long action labels: the dialog must wrap inside the viewport.
    stress: () => (
      <Dialog defaultOpen>
        <DialogTrigger asChild>
          <Button variant="secondary">{stressName("dialog-trigger")}</Button>
        </DialogTrigger>
        <DialogContent className="max-h-dvh overflow-y-auto sm:max-w-md">
          <DialogHeader className="pr-10">
            <DialogTitle>{LONG_TOKEN.slice(0, 84)}</DialogTitle>
            <DialogDescription>
              {stressName("dialog-description")}
            </DialogDescription>
          </DialogHeader>
          <p>{stressText("dialog-body")}</p>
          <DialogFooter showCloseButton>
            <Button variant="danger">{stressName("dialog-action")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    ),
    container: 300,
  },
};

export const covered: Covered = {
  DialogTrigger: "inside the Dialog fixture",
  DialogPortal: "inside the Dialog fixture: DialogContent renders through it",
  DialogOverlay: "inside the Dialog fixture: DialogContent renders it",
  DialogContent: "inside the Dialog fixture",
  DialogHeader: "inside the Dialog fixture",
  DialogFooter: "inside the Dialog fixture (with its close button in stress)",
  DialogTitle: "inside the Dialog fixture",
  DialogDescription: "inside the Dialog fixture",
  DialogClose: "inside the Dialog fixture",
};
