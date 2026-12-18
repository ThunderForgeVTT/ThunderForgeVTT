import type { MockContext, Overrides } from "../mock/generate";

/**
 * Spec 104: the values a page needs that the generator cannot guess, by
 * `Type.field`. Each key is checked against the schema by
 * `pnpm layout:fixtures` (FR-003), so a field renamed on the server fails
 * there, before any browser starts.
 */
export const overrides: Overrides = {
  // Spec 114: a route switches flags on with `flags` in `routes.ts`, so a
  // flag-guarded part is measured where it shows. Every other route sees no
  // flag on, as it did when the generator made up the keys.
  "AppQueryRoot.featureFlags": (ctx: MockContext) =>
    (ctx.flags ?? []).map((key) => ({ key, on: true })),
  // Spec 115: the admin's feature cards. A card whose feature is off hides
  // its sections, so a route that names flags has every card on and every
  // section is measured. The mock cannot tell one card's switch from
  // another's, so it is all or none; every other route sees whatever the
  // generator makes up, as before.
  "AdminFeature.on": (ctx: MockContext) => (ctx.flags ?? []).length > 0,
};
