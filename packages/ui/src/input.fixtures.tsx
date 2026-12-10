import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Input } from "./input.tsx";
import { Label } from "./label.tsx";

export const fixtures: Fixtures = {
  Input: {
    ordinary: () => (
      <div className="grid gap-4">
        <div className="grid gap-2">
          <Label htmlFor="fixture-world-name">World name</Label>
          <Input id="fixture-world-name" defaultValue="The Ashen Vale" />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-password">Password</Label>
          <Input
            id="fixture-password"
            type="password"
            defaultValue="hunter22"
          />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-search">Search worlds</Label>
          <Input
            id="fixture-search"
            type="search"
            placeholder="Search by name"
          />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-invalid">Invite code</Label>
          <Input id="fixture-invalid" aria-invalid defaultValue="XXXX" />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-disabled">Instance URL</Label>
          <Input
            id="fixture-disabled"
            disabled
            defaultValue="https://thunderforge.example"
          />
        </div>
      </div>
    ),
    // A value that does not break and a long placeholder: an input scrolls
    // its own text, it must not grow past its container.
    stress: () => (
      <div className="grid gap-4">
        <div className="grid gap-2">
          <Label htmlFor="fixture-long-value">World name</Label>
          <Input id="fixture-long-value" defaultValue={LONG_TOKEN} />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-long-placeholder">Search</Label>
          <Input
            id="fixture-long-placeholder"
            placeholder={stressName("input-placeholder")}
          />
        </div>
      </div>
    ),
    empty: () => (
      <div className="grid gap-2">
        <Label htmlFor="fixture-empty">World name</Label>
        <Input id="fixture-empty" />
      </div>
    ),
    container: 260,
  },
};
