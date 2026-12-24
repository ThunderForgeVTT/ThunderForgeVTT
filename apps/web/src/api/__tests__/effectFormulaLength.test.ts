import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { addAbilityEffect, updateAbilityEffect } from "@/api/abilities";
import { addItemEffect, updateItemEffect } from "@/api/items";

/**
 * The server refuses an effect formula over the dice length bound when it is
 * saved (hardening follow-up, 2026-12-23). The effect editors
 * (`ItemEffectEditor`, `AbilityEffectEditor`) show a failed save's
 * `err.message` in their error badge, so the refusal reaches the person
 * only if each save call rejects with the server's sentence unchanged.
 */

const REFUSAL = "formula is longer than 1000 characters";

let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  fetchMock = vi.fn(
    async () =>
      new Response(
        JSON.stringify({ data: null, errors: [{ message: REFUSAL }] }),
        { status: 200, headers: { "content-type": "application/json" } },
      ),
  );
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const long = `1d20${"+1".repeat(600)}`;

describe("saving an overlong effect formula", () => {
  it("rejects with the server's refusal on every effect save", async () => {
    const item = {
      effectType: "DAMAGE" as const,
      formula: long,
      target: "Hit Points",
    };
    const ability = { ...item };
    for (const save of [
      () => addItemEffect("item-1", item),
      () => updateItemEffect("effect-1", item),
      () => addAbilityEffect("ability-1", ability),
      () => updateAbilityEffect("effect-2", ability),
    ]) {
      await expect(save()).rejects.toThrow(REFUSAL);
    }
    // The formula went to the server as typed: the bound is the server's.
    for (const [, init] of fetchMock.mock.calls) {
      const body = JSON.parse(String((init as RequestInit).body));
      expect(body.variables.effect.formula).toBe(long);
    }
  });
});
