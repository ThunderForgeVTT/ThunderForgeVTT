import { describe, expect, it, vi } from "vitest";
import { applyPlayPanelWorldEvent } from "../playPanels";

describe("spec 126 play-panel events", () => {
  it("routes saves, effects and rules marks to their handlers", () => {
    const onSaveMade = vi.fn();
    const onEffectChanged = vi.fn();
    const onRulesMarkChanged = vi.fn();
    const handlers = { onSaveMade, onEffectChanged, onRulesMarkChanged };
    applyPlayPanelWorldEvent(handlers, {
      event_code: 50,
      token_event: { saveId: "s1" },
    });
    applyPlayPanelWorldEvent(handlers, {
      event_code: 51,
      token_event: { effectId: "e1" },
    });
    applyPlayPanelWorldEvent(handlers, {
      event_code: 52,
      token_event: { entryKind: "condition", entryId: "grappled" },
    });
    expect(onSaveMade).toHaveBeenCalledWith("s1");
    expect(onEffectChanged).toHaveBeenCalledWith("e1");
    expect(onRulesMarkChanged).toHaveBeenCalledWith("condition", "grappled");
  });
});
