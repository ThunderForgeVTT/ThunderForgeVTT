import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Button } from "./button/Button.tsx";
import {
  Sheet,
  SheetClose,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from "./sheet.tsx";

/** Open from the right: a panel of settings with actions at its foot. */
export const fixtures: Fixtures = {
  Sheet: {
    ordinary: () => (
      <Sheet defaultOpen>
        <SheetTrigger asChild>
          <Button variant="secondary" icon="settings">
            Scene settings
          </Button>
        </SheetTrigger>
        <SheetContent>
          <SheetHeader>
            <SheetTitle>Scene settings</SheetTitle>
            <SheetDescription>
              Lighting, grid and fog for The Crypt.
            </SheetDescription>
          </SheetHeader>
          <div className="grid gap-2 px-4">
            <p>Grid size: 70px</p>
            <p>Global light: off</p>
          </div>
          <SheetFooter>
            <Button>Save the scene</Button>
            <SheetClose asChild>
              <Button variant="ghost">Close</Button>
            </SheetClose>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    ),
    stress: () => (
      <Sheet defaultOpen>
        <SheetTrigger asChild>
          <Button variant="secondary">{stressName("sheet-trigger")}</Button>
        </SheetTrigger>
        <SheetContent side="left">
          <SheetHeader className="pr-12">
            <SheetTitle>{LONG_TOKEN.slice(0, 84)}</SheetTitle>
            <SheetDescription>
              {stressName("sheet-description")}
            </SheetDescription>
          </SheetHeader>
          <p className="px-4">{stressText("sheet-body")}</p>
          <SheetFooter>
            <Button>{stressName("sheet-action")}</Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    ),
    container: 300,
  },
};

export const covered: Covered = {
  SheetTrigger: "inside the Sheet fixture",
  SheetClose: "inside the Sheet fixture",
  SheetContent: "inside the Sheet fixture (right in ordinary, left in stress)",
  SheetHeader: "inside the Sheet fixture",
  SheetFooter: "inside the Sheet fixture",
  SheetTitle: "inside the Sheet fixture",
  SheetDescription: "inside the Sheet fixture",
};
