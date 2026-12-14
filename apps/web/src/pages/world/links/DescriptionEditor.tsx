import { lazy } from "react";
import { EditorLoading } from "@thunderforge/ui/lazy-boundary/EditorLoading.tsx";
import { LazyBoundary } from "@thunderforge/ui/lazy-boundary/LazyBoundary.tsx";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";

// CodeMirror is heavy, and most visits to an actor's or an item's page are
// to read it, so the editor loads when an edit opens.
const LoreMarkdownEditor = lazy(
  retryImport(() =>
    import("@/pages/world/lore/LoreMarkdownEditor").then((module) => ({
      default: module.LoreMarkdownEditor,
    })),
  ),
);

/**
 * Spec 105 US5 (T066): an actor's or an item's description, written with
 * the lore's editor, so `[[` offers the world's lore, characters, items,
 * scenes and objectives to link, as it does in lore.
 */
export function DescriptionEditor({
  worldId,
  value,
  onChange,
  disabled,
  label = "Description",
  testId,
}: {
  worldId: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  label?: string;
  testId: string;
}) {
  return (
    <LazyBoundary what="The editor" fallback={<EditorLoading value={value} />}>
      <LoreMarkdownEditor
        worldId={worldId}
        value={value}
        onChange={onChange}
        disabled={disabled}
        label={label}
        testId={testId}
      />
    </LazyBoundary>
  );
}
