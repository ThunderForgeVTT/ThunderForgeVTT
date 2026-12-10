import { lazy } from "react";
import { EditorLoading } from "@thunderforge/ui/lazy-boundary/EditorLoading.tsx";
import { LazyBoundary } from "@thunderforge/ui/lazy-boundary/LazyBoundary.tsx";
import type { LoreMarkdownEditorProps } from "./LoreMarkdownEditor";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";

// Spec 068 FR-002: CodeMirror is the largest thing this app ships after the
// engine, and a lore entry is read far more often than it is edited.
const Editor = lazy(
  retryImport(() =>
    import("./LoreMarkdownEditor").then((module) => ({
      default: module.LoreMarkdownEditor,
    })),
  ),
);

/** `LoreMarkdownEditor`, loaded when it is on screen. */
export function LazyLoreMarkdownEditor(props: LoreMarkdownEditorProps) {
  return (
    <LazyBoundary
      what="The editor"
      fallback={<EditorLoading value={props.value} />}
    >
      <Editor {...props} />
    </LazyBoundary>
  );
}
