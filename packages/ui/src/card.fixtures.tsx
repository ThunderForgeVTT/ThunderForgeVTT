import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Button } from "./button/Button.tsx";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "./card.tsx";

export const fixtures: Fixtures = {
  Card: {
    ordinary: () => (
      <div className="grid gap-4">
        <Card>
          <CardHeader>
            <CardTitle>The Ashen Vale</CardTitle>
            <CardDescription>A fantasy ruleset, four players</CardDescription>
            <CardAction>
              <Button size="sm" variant="ghost">
                Edit
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <p>The party reached the lantern gate at dusk and made camp.</p>
          </CardContent>
          <CardFooter>
            <Button size="sm">Enter world</Button>
          </CardFooter>
        </Card>
        <Card size="sm">
          <CardHeader>
            <CardTitle>Session notes</CardTitle>
          </CardHeader>
          <CardContent>Nothing written yet.</CardContent>
        </Card>
      </div>
    ),
    // Every slot at its longest, in a column as narrow as a sidebar.
    stress: () => (
      <Card>
        <CardHeader>
          <CardTitle>{LONG_TOKEN}</CardTitle>
          <CardDescription>{stressName("card-description")}</CardDescription>
          <CardAction>
            <Button size="sm" variant="ghost">
              Edit
            </Button>
          </CardAction>
        </CardHeader>
        <CardContent>
          <p>{stressText("card-content")}</p>
        </CardContent>
        <CardFooter className="flex-wrap gap-2">
          <Button size="sm">{stressName("card-footer")}</Button>
        </CardFooter>
      </Card>
    ),
    container: 300,
  },
};

export const covered: Covered = {
  CardHeader: "inside the Card fixture",
  CardTitle: "inside the Card fixture",
  CardDescription: "inside the Card fixture",
  CardAction: "inside the Card fixture",
  CardContent: "inside the Card fixture",
  CardFooter: "inside the Card fixture",
};
