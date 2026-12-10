import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Input } from "../input.tsx";
import { Textarea } from "../textarea.tsx";
import { Field } from "./Field.tsx";

export const fixtures: Fixtures = {
  Field: {
    // A label with an input, one with a hint, one with an accent and one
    // showing an error, as the auth and ability forms use them.
    ordinary: () => (
      <div className="grid gap-4">
        <Field label="Ability name" htmlFor="fixture-ability-name">
          <Input id="fixture-ability-name" defaultValue="Fireball" />
        </Field>
        <Field
          label="Local account password"
          htmlFor="fixture-password"
          hint="ThunderForge requires explicit confirmation before linking a provider to an existing local account."
        >
          <Input id="fixture-password" type="password" />
        </Field>
        <Field label="World name" htmlFor="fixture-world" accent="Required">
          <Input id="fixture-world" defaultValue="The Ashen Vale" />
        </Field>
        <Field
          label="Username"
          htmlFor="fixture-username"
          error="That username is already taken."
        >
          <Input id="fixture-username" aria-invalid defaultValue="gm" />
        </Field>
      </div>
    ),
    // Every text slot at its worst: a label that does not break beside an
    // accent, a long value, a long hint, and an error with a long token.
    stress: () => (
      <div className="grid gap-4">
        <Field
          label={LONG_TOKEN}
          htmlFor="fixture-stress-label"
          accent={stressName("field-accent")}
        >
          <Input id="fixture-stress-label" defaultValue={LONG_TOKEN} />
        </Field>
        <Field
          label={stressName("field-label")}
          htmlFor="fixture-stress-hint"
          hint={stressText("field-hint")}
        >
          <Textarea
            id="fixture-stress-hint"
            defaultValue={stressText("field-value")}
          />
        </Field>
        <Field
          label="Username"
          htmlFor="fixture-stress-error"
          error={stressText("field-error")}
        >
          <Input id="fixture-stress-error" aria-invalid />
        </Field>
      </div>
    ),
    container: 280,
  },
};
