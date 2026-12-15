import { useMemo, useState } from "react";
import {
  type Completion,
  type CompletionContext,
  type CompletionResult,
  autocompletion,
} from "@codemirror/autocomplete";
import { markdown } from "@codemirror/lang-markdown";
import { EditorView } from "@codemirror/view";
import CodeMirror from "@uiw/react-codemirror";
import { getLoreLinkTargets, uploadLoreImage } from "@/api/lore";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { useTheme } from "@/hooks/theme-context";
import type { LoreLinkTargetKind } from "@/types/lore";

/** Spec 108: the blocks an entry can hold, offered after `:::`. */
const LORE_BLOCKS: { kind: string; detail: string }[] = [
  { kind: "letter", detail: "An in-world letter" },
  { kind: "notice", detail: "A notice pinned to a board" },
  { kind: "handout", detail: "A handout for the table" },
  { kind: "secret", detail: "Only the Game Master sees it, until revealed" },
];

/** Spec 025 (T003): a total map, replacing a binary ternary that labelled every
 * non-lore candidate "Actor" — so item candidates (returned by the backend
 * since spec 013) displayed as "Actor" in the `[[` autocomplete. A map also
 * makes adding a fifth target kind a one-line change that the type checker
 * enforces, rather than a silently-wrong fallback. */
const LORE_LINK_TARGET_LABELS: Record<LoreLinkTargetKind, string> = {
  LORE_ENTRY: "Lore",
  ACTOR: "Actor",
  ITEM: "Item",
  ABILITY: "Ability",
  SCENE: "Scene",
  OBJECTIVE: "Objective",
};

export interface LoreMarkdownEditorProps {
  /** The entry images are uploaded to. Without one (an actor's or an
   * item's description, spec 105 T066) pasting or dropping an image does
   * nothing special: links and `[[` work, image upload does not. */
  loreEntryId?: string;
  worldId: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  /**
   * The editor's accessible name. CodeMirror's editable surface is a
   * `contenteditable` with `role="textbox"`, and a `<label>` elsewhere on the
   * page does not reach it, so without this a screen reader announces an
   * unnamed text box (axe `aria-input-field-name`).
   */
  label?: string;
  /** The wrapper's test id. */
  testId?: string;
}

/**
 * Spec 021: migrated off a plain `<textarea>` onto the same CodeMirror
 * editor Session Notes uses (MarkdownCodeEditor.tsx) — syntax
 * highlighting, line numbers, a real (heading-based) fold gutter. Two
 * features from the original spec 012 `<textarea>` implementation are
 * rebuilt against CodeMirror's own extension system instead of raw DOM
 * events, with identical user-facing behavior (research.md R2/R3):
 *  - `[[`-trigger autocomplete (lore entries + actors) via
 *    `@codemirror/autocomplete`'s `autocompletion()` — its own popover,
 *    not the old Radix `Popover`.
 *  - paste/drop image upload via `EditorView.domEventHandlers`, calling
 *    the same `uploadLoreImage` mutation and inserting the same
 *    `![name](url)` markdown at the cursor.
 */
export function LoreMarkdownEditor({
  loreEntryId,
  worldId,
  value,
  onChange,
  disabled,
  label = "Lore entry content",
  testId = "lore-markdown-editor-textarea",
}: LoreMarkdownEditorProps) {
  const { theme } = useTheme();
  const [isUploading, setIsUploading] = useState(false);
  const [uploadError, setUploadError] = useState<string | null>(null);

  const extensions = useMemo(() => {
    const uploadFile = (file: File, view: EditorView): boolean => {
      if (!loreEntryId) return false;
      setIsUploading(true);
      setUploadError(null);
      uploadLoreImage(loreEntryId, file)
        .then((asset) => {
          const text = `![${file.name}](${asset.url})`;
          const pos = view.state.selection.main.head;
          view.dispatch({
            changes: { from: pos, insert: text },
            selection: { anchor: pos + text.length },
          });
        })
        .catch((err) => {
          setUploadError(
            err instanceof Error ? err.message : "Failed to upload image",
          );
        })
        .finally(() => {
          setIsUploading(false);
        });
      return true;
    };

    const loreLinkCompletionSource = async (
      context: CompletionContext,
    ): Promise<CompletionResult | null> => {
      const match = context.matchBefore(/\[\[[^[\]]*/);
      if (!match) {
        return null;
      }
      const prefix = match.text.slice(2);
      let targets;
      try {
        targets = await getLoreLinkTargets(worldId, prefix);
      } catch {
        return null;
      }
      if (targets.length === 0) {
        return null;
      }
      // CodeMirror's own completion popup filters options by fuzzy-
      // matching each `label` against the document text in [from, pos) —
      // that range must NOT include the literal "[[" (no label contains
      // it), or every option silently fails the filter and the popup
      // never renders even though this source found real matches
      // (confirmed live: the network call succeeded and options were
      // built, but nothing showed until this was fixed). `from` here is
      // therefore the position right after "[[", not "[[" itself — the
      // wider replacement (removing "[[" too) happens via a function
      // `apply` below instead of the default string-apply, which only
      // replaces [from, to).
      const options: Completion[] = targets.map((target) => ({
        label: target.title,
        detail: LORE_LINK_TARGET_LABELS[target.kind] ?? "Link",
        apply: (
          view: EditorView,
          _completion: Completion,
          _from: number,
          to: number,
        ) => {
          const text = `[[${target.title}]]`;
          view.dispatch({
            changes: { from: match.from, to, insert: text },
            selection: { anchor: match.from + text.length },
          });
        },
      }));
      return { from: match.from + 2, options };
    };

    // Spec 108 (FR-006, FR-026): `:::` at the start of a line offers the
    // blocks the entry can hold, and writes the whole fence.
    const blockCompletionSource = (
      context: CompletionContext,
    ): CompletionResult | null => {
      const match = context.matchBefore(/^:::[a-z]*/m);
      if (!match) {
        return null;
      }
      const line = context.state.doc.lineAt(match.from);
      if (line.from !== match.from) {
        return null;
      }
      const options: Completion[] = LORE_BLOCKS.map((block) => ({
        label: `:::${block.kind}`,
        detail: block.detail,
        apply: (view: EditorView, _c: Completion, from: number, to: number) => {
          const text = `:::${block.kind}\n\n:::`;
          view.dispatch({
            changes: { from, to, insert: text },
            selection: { anchor: from + block.kind.length + 4 },
          });
        },
      }));
      return { from: match.from, options };
    };

    return [
      markdown(),
      // Prose wraps at the editor's edge. Unwrapped, one long paragraph set
      // the width of every card holding the editor (spec 104).
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ "aria-label": label }),
      // The placeholder sits on the active line's highlight, where both the
      // editor theme's grey and the app's muted grey fall under 4.5:1
      // (spec 104 layout suite); a softened foreground passes on both.
      EditorView.theme({
        ".cm-placeholder": {
          color: "color-mix(in srgb, var(--foreground) 72%, transparent)",
        },
      }),
      autocompletion({
        override: [loreLinkCompletionSource, blockCompletionSource],
      }),
      EditorView.domEventHandlers({
        paste(event, view) {
          const items = Array.from(event.clipboardData?.items ?? []);
          const imageItem = items.find((item) =>
            item.type.startsWith("image/"),
          );
          const file = imageItem?.getAsFile();
          if (!file || !loreEntryId) {
            return false;
          }
          event.preventDefault();
          return uploadFile(file, view);
        },
        drop(event, view) {
          const files = Array.from(event.dataTransfer?.files ?? []);
          const imageFile = files.find((file) =>
            file.type.startsWith("image/"),
          );
          if (!imageFile || !loreEntryId) {
            return false;
          }
          event.preventDefault();
          return uploadFile(imageFile, view);
        },
      }),
    ];
  }, [label, loreEntryId, worldId]);

  return (
    <div className="grid gap-2" data-testid={testId}>
      <CodeMirror
        value={value}
        onChange={onChange}
        extensions={extensions}
        theme={theme}
        editable={!disabled && !isUploading}
        // closeBrackets: `basicSetup` enables it by default, and it
        // treats backtick as a pairable character — auto-inserting a
        // matching closing backtick corrupts a fenced code block the
        // moment you type its opening ``` (confirmed live: it silently
        // mangled a ```js fence into an empty code block). Markdown
        // doesn't benefit from bracket-pairing the way code languages
        // do, so it's off entirely rather than only for backticks.
        // autocompletion: this editor supplies its own via `extensions`
        // above (the `[[Title]]` source) — basicSetup's default ambient
        // one would otherwise run alongside it for no reason.
        basicSetup={{
          lineNumbers: true,
          foldGutter: true,
          closeBrackets: false,
          autocompletion: false,
        }}
        placeholder="Write this entry's lore using Markdown — tables, task lists, code blocks, `[[Other Entry]]` links, pasted images, and `:::letter`, `:::notice`, `:::handout` and `:::secret` blocks are all supported."
      />

      {isUploading ? (
        <StatusBadge variant="info">Uploading image…</StatusBadge>
      ) : uploadError ? (
        <StatusBadge variant="danger">{uploadError}</StatusBadge>
      ) : null}
    </div>
  );
}
