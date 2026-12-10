import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Button } from "./button/Button.tsx";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuPortal,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./dropdown-menu.tsx";

/** Open, as CanvasContextMenu shows it: the thing's name, then its actions. */
export const fixtures: Fixtures = {
  DropdownMenu: {
    ordinary: () => (
      <DropdownMenu defaultOpen modal={false}>
        <DropdownMenuTrigger asChild>
          <Button variant="secondary">Goblin archer</Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent className="w-auto min-w-48">
          <DropdownMenuLabel>Goblin archer</DropdownMenuLabel>
          <DropdownMenuGroup>
            <DropdownMenuItem>
              Attack
              <DropdownMenuShortcut>A</DropdownMenuShortcut>
            </DropdownMenuItem>
            <DropdownMenuItem>Change hit points</DropdownMenuItem>
            <DropdownMenuItem disabled>Open the door</DropdownMenuItem>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuCheckboxItem checked>
            Visible to players
          </DropdownMenuCheckboxItem>
          <DropdownMenuRadioGroup value="normal">
            <DropdownMenuLabel inset>Size</DropdownMenuLabel>
            <DropdownMenuRadioItem value="small">Small</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="normal">Medium</DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
          <DropdownMenuSeparator />
          <DropdownMenuSub>
            <DropdownMenuSubTrigger>Move to level</DropdownMenuSubTrigger>
            <DropdownMenuPortal>
              <DropdownMenuSubContent>
                <DropdownMenuItem>Ground floor</DropdownMenuItem>
                <DropdownMenuItem>Crypt</DropdownMenuItem>
              </DropdownMenuSubContent>
            </DropdownMenuPortal>
          </DropdownMenuSub>
          <DropdownMenuItem variant="destructive">
            Remove from the scene
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    ),
    // A name that will not break, long action labels, many actions, and the
    // submenu open.
    stress: () => (
      <DropdownMenu defaultOpen modal={false}>
        <DropdownMenuTrigger asChild>
          <Button variant="secondary">{stressName("menu-trigger")}</Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent className="w-auto min-w-48">
          <DropdownMenuLabel>{LONG_TOKEN.slice(0, 84)}</DropdownMenuLabel>
          {Array.from({ length: 12 }, (_, i) => (
            <DropdownMenuItem key={i}>
              {stressName(`menu-item-${i}`)}
              {i === 0 ? (
                <DropdownMenuShortcut>Ctrl+Shift+A</DropdownMenuShortcut>
              ) : null}
            </DropdownMenuItem>
          ))}
          <DropdownMenuCheckboxItem checked>
            {stressName("menu-check")}
          </DropdownMenuCheckboxItem>
          <DropdownMenuSub defaultOpen>
            <DropdownMenuSubTrigger>
              {stressName("menu-sub")}
            </DropdownMenuSubTrigger>
            <DropdownMenuPortal>
              <DropdownMenuSubContent>
                <DropdownMenuItem>{LONG_TOKEN.slice(0, 60)}</DropdownMenuItem>
                <DropdownMenuItem>
                  {stressName("menu-sub-item")}
                </DropdownMenuItem>
              </DropdownMenuSubContent>
            </DropdownMenuPortal>
          </DropdownMenuSub>
          <DropdownMenuItem variant="destructive">
            {stressName("menu-remove")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    ),
    container: 280,
  },
};

export const covered: Covered = {
  DropdownMenuPortal: "inside the DropdownMenu fixture, around the submenu",
  DropdownMenuTrigger: "inside the DropdownMenu fixture",
  DropdownMenuContent: "inside the DropdownMenu fixture",
  DropdownMenuGroup: "inside the DropdownMenu fixture",
  DropdownMenuLabel: "inside the DropdownMenu fixture",
  DropdownMenuItem: "inside the DropdownMenu fixture",
  DropdownMenuCheckboxItem: "inside the DropdownMenu fixture",
  DropdownMenuRadioGroup: "inside the DropdownMenu fixture's ordinary input",
  DropdownMenuRadioItem: "inside the DropdownMenu fixture's ordinary input",
  DropdownMenuSeparator: "inside the DropdownMenu fixture's ordinary input",
  DropdownMenuShortcut: "inside the DropdownMenu fixture",
  DropdownMenuSub: "inside the DropdownMenu fixture (open in stress)",
  DropdownMenuSubTrigger: "inside the DropdownMenu fixture",
  DropdownMenuSubContent:
    "inside the DropdownMenu fixture's stress input, open",
};
