import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";

const KIND_NAMES: Record<string, string> = {
  letter: "A letter",
  notice: "A notice",
  handout: "A handout",
};

/** The kind of an in-world document, from its server-given class. */
export function documentKind(aside: Element): string {
  const match = /lore-doc-(letter|notice|handout)/.exec(aside.className);
  return match?.[1] ?? "handout";
}

export interface LoreDocumentViewProps {
  /** The document's sanitized HTML, as the entry rendered it. */
  html: string | null;
  kind: string;
  onClose: () => void;
}

/**
 * Spec 108 (FR-006): one in-world document on its own, large, for turning
 * the screen to the table. Its words are the entry's own server-sanitized
 * HTML, so nothing here re-renders or re-trusts them.
 */
export function LoreDocumentView({
  html,
  kind,
  onClose,
}: LoreDocumentViewProps) {
  return (
    <Dialog open={html !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        className="max-h-[90vh] overflow-y-auto sm:max-w-3xl"
        data-testid="lore-document-view"
      >
        <DialogHeader>
          <DialogTitle>{KIND_NAMES[kind] ?? "A document"}</DialogTitle>
          <DialogDescription>
            Shown on its own, to hand to the table.
          </DialogDescription>
        </DialogHeader>
        <div
          className="lore-markdown text-lg"
          // Safe: the entry's server-sanitized HTML (see LoreMarkdownRenderer).
          dangerouslySetInnerHTML={{ __html: html ?? "" }}
        />
      </DialogContent>
    </Dialog>
  );
}
