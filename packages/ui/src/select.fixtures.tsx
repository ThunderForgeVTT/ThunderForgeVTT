import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "./select.tsx";

/** Open, shaped like a picker of a world's rules (generic names: shared
 * code names no game system). */
export const fixtures: Fixtures = {
  Select: {
    ordinary: () => (
      <Select defaultValue="first" defaultOpen>
        <SelectTrigger aria-label="Game system">
          <SelectValue placeholder="Select a system" />
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            <SelectLabel>Full-time</SelectLabel>
            <SelectItem value="first">The first ruleset</SelectItem>
            <SelectItem value="second">The second ruleset</SelectItem>
          </SelectGroup>
          <SelectSeparator />
          <SelectGroup>
            <SelectLabel>Others</SelectLabel>
            <SelectItem value="third">A third ruleset</SelectItem>
            <SelectItem value="generic" disabled>
              Generic (coming)
            </SelectItem>
          </SelectGroup>
        </SelectContent>
      </Select>
    ),
    // A chosen value that will not break, and more options than fit, so
    // the scroll buttons show.
    stress: () => (
      <Select defaultValue="long" defaultOpen>
        <SelectTrigger aria-label="Game system">
          <SelectValue placeholder="Select a system" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="long">{LONG_TOKEN.slice(0, 84)}</SelectItem>
          {Array.from({ length: 40 }, (_, i) => (
            <SelectItem key={i} value={`system-${i}`}>
              {stressName(`select-${i}`)}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    ),
    empty: () => (
      <Select>
        <SelectTrigger aria-label="Game system" disabled>
          <SelectValue placeholder="Select a system" />
        </SelectTrigger>
        <SelectContent />
      </Select>
    ),
    container: 260,
  },
};

export const covered: Covered = {
  SelectContent: "inside the Select fixture",
  SelectGroup: "inside the Select fixture's ordinary input",
  SelectItem: "inside the Select fixture",
  SelectLabel: "inside the Select fixture's ordinary input",
  SelectSeparator: "inside the Select fixture's ordinary input",
  SelectTrigger: "inside the Select fixture",
  SelectValue: "inside the Select fixture",
  SelectScrollUpButton:
    "inside SelectContent; shown by the Select fixture's stress input when the list overflows",
  SelectScrollDownButton:
    "inside SelectContent; shown by the Select fixture's stress input when the list overflows",
};
