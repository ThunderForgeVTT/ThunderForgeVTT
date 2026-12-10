import type { Overrides } from "../mock/generate";

/**
 * Spec 104: the values a page needs that the generator cannot guess, by
 * `Type.field`. Each key is checked against the schema by
 * `pnpm layout:fixtures` (FR-003), so a field renamed on the server fails
 * there, before any browser starts.
 */
export const overrides: Overrides = {};
