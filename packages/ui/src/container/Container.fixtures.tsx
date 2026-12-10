import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Container } from "./Container.tsx";

export const fixtures: Fixtures = {
  // A page's width: no `container`, it takes the viewport's.
  Container: {
    ordinary: () => (
      <div className="grid gap-6">
        <Container className="grid gap-2">
          <h1 className="text-2xl font-semibold">Service status</h1>
          <p className="text-muted-foreground">
            Everything this instance runs on, and whether it answers.
          </p>
        </Container>
        <Container narrow className="grid gap-2">
          <h2 className="text-xl font-semibold">Terms of service</h2>
          <p>By using this instance you agree to play nicely with others.</p>
        </Container>
      </div>
    ),
    stress: () => (
      <div className="grid gap-6">
        <Container className="grid gap-2">
          <h1 className="text-2xl font-semibold">{LONG_TOKEN}</h1>
          <p>{stressText("container")}</p>
        </Container>
        <Container narrow className="grid gap-2">
          <h2 className="text-xl font-semibold">
            {stressName("container-narrow")}
          </h2>
          <p>{stressText("container-narrow")}</p>
        </Container>
      </div>
    ),
  },
};
