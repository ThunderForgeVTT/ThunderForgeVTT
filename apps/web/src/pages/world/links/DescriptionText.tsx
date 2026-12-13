import { useEffect, useState } from "react";
import { getActorDescriptionHtml } from "@/api/actors";
import { LoreMarkdownRenderer } from "@/pages/world/lore/LoreMarkdownRenderer";
import { cn } from "@/lib/utils";

/**
 * Spec 105 (T066, FR-023): a description as the server rendered it for this
 * reader, `[[links]]` and all; the raw text while that is not there (an
 * older reply, the demo).
 */
export function DescriptionText({
  text,
  html,
  className,
  testId,
}: {
  text: string | null | undefined;
  html: string | null | undefined;
  className?: string;
  testId?: string;
}) {
  if (!text?.trim()) {
    return (
      <p
        className={cn("text-sm text-muted-foreground italic", className)}
        data-testid={testId}
      >
        No description.
      </p>
    );
  }
  return (
    <div className={cn("text-sm", className)} data-testid={testId}>
      {html ? (
        <LoreMarkdownRenderer html={html} />
      ) : (
        <p className="whitespace-pre-wrap">{text}</p>
      )}
    </div>
  );
}

/** An actor's description, its HTML read when the text changes. */
export function ActorDescriptionText({
  worldId,
  actorId,
  text,
  className,
}: {
  worldId: string;
  actorId: string;
  text: string | null | undefined;
  className?: string;
}) {
  const [rendered, setRendered] = useState<{
    text: string;
    html: string | null;
  } | null>(null);
  useEffect(() => {
    if (!text?.trim()) return;
    let live = true;
    getActorDescriptionHtml(worldId, actorId)
      .catch(() => null)
      .then((html) => {
        if (live) setRendered({ text, html });
      });
    return () => {
      live = false;
    };
  }, [worldId, actorId, text]);
  return (
    <DescriptionText
      text={text}
      html={rendered && rendered.text === text ? rendered.html : null}
      className={className}
      testId="actor-description-text"
    />
  );
}
