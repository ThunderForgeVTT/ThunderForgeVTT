import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Card } from "./Card.tsx";

const SURFACES = [
  "default",
  "strong",
  "parchment",
  "stone",
  "leather",
] as const;

export const fixtures: Fixtures = {
  Card: {
    ordinary: () => (
      <div className="grid gap-4">
        {SURFACES.map((surface) => (
          <Card key={surface} surface={surface} className="grid gap-3 p-6">
            <h3 className="text-lg font-semibold">Record</h3>
            <p className="max-w-[70ch] text-sm text-muted-foreground">
              Every pause, in force or lifted, newest first.
            </p>
            <Button size="sm" className="justify-self-start">
              Return home
            </Button>
          </Card>
        ))}
      </div>
    ),
    stress: () => (
      <Card surface="parchment" className="grid gap-3 p-6">
        <h3 className="text-lg font-semibold">{LONG_TOKEN}</h3>
        <p className="text-sm text-muted-foreground">{stressText("card")}</p>
        <Button size="sm" className="justify-self-start">
          {stressName("card-button")}
        </Button>
      </Card>
    ),
    container: 300,
  },
};
