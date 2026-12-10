import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Card } from "../card/Card.tsx";
import { Grid } from "./Grid.tsx";

const NAMES = ["The Ashen Vale", "Lantern Hollow", "Ember Crown", "Rook Marsh"];

export const fixtures: Fixtures = {
  Grid: {
    ordinary: () => (
      <div className="grid gap-8">
        <Grid>
          {NAMES.map((name) => (
            <Card key={name} className="grid gap-2 p-6">
              <h3 className="font-semibold">{name}</h3>
              <p className="text-sm text-muted-foreground">Four players</p>
            </Card>
          ))}
        </Grid>
        <Grid columns="three">
          {NAMES.map((name) => (
            <Card key={name} className="grid gap-2 p-6">
              <h3 className="font-semibold">{name}</h3>
              <p className="text-sm text-muted-foreground">Four players</p>
            </Card>
          ))}
        </Grid>
      </div>
    ),
    // Many tiles, every one with a long name; the narrowest viewport is
    // just wider than the two-column track's 280px minimum.
    stress: () => (
      <div className="grid gap-8">
        {(["two", "three"] as const).map((columns) => (
          <Grid key={columns} columns={columns}>
            {Array.from({ length: 12 }, (_, i) => (
              <Card key={i} className="grid gap-2 p-6">
                <h3 className="font-semibold">
                  {i % 3 === 0
                    ? LONG_TOKEN
                    : stressName(`grid-${columns}-${i}`)}
                </h3>
                <p className="text-sm text-muted-foreground">
                  {stressText(`grid-${columns}-${i}`)}
                </p>
              </Card>
            ))}
          </Grid>
        ))}
      </div>
    ),
  },
};
