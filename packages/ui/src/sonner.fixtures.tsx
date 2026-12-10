import { useEffect } from "react";
import { toast } from "sonner";
import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Toaster } from "./sonner.tsx";

/**
 * Raises toasts once mounted. Each has an id, so StrictMode's second effect
 * updates the same toast instead of adding one, and no duration, so they
 * stay while every width is measured. Rendered after the Toaster so it is
 * already listening.
 */
function Raise({ stress }: { stress: boolean }) {
  useEffect(() => {
    const keep = { duration: Number.POSITIVE_INFINITY };
    if (stress) {
      toast.error(LONG_TOKEN.slice(0, 84), {
        ...keep,
        id: "a",
        description: stressText("toast"),
      });
      toast.success(stressName("toast-b"), { ...keep, id: "b" });
      toast.info(stressName("toast-c"), {
        ...keep,
        id: "c",
        action: { label: stressName("toast-action"), onClick: () => {} },
      });
    } else {
      toast.success("Scene saved", { ...keep, id: "a" });
      toast("Mira joined the table", {
        ...keep,
        id: "b",
        description: "She is seated as a player.",
        action: { label: "Undo", onClick: () => {} },
      });
    }
  }, [stress]);
  return null;
}

export const fixtures: Fixtures = {
  Toaster: {
    ordinary: () => (
      <>
        <p>The page the toasts sit over.</p>
        <Toaster />
        <Raise stress={false} />
      </>
    ),
    stress: () => (
      <>
        <p>{stressName("toast-page")}</p>
        <Toaster expand />
        <Raise stress />
      </>
    ),
  },
};
