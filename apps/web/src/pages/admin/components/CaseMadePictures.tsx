import { useEffect, useState } from "react";
import { getModerationCasePictures } from "@/api/moderation";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import type { ModerationCasePicture } from "@/types/moderation";

const MADE_FOR: Record<string, string> = {
  actor: "a character",
  lore_entry: "a lore entry",
  world: "a world",
  scene: "a scene",
  actor_sheet: "a reference sheet",
  place_view: "a place view",
};

/** The list itself, for a loaded case. */
export function MadePictures({
  pictures,
}: {
  pictures: ModerationCasePicture[];
}) {
  if (pictures.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        No kept picture was made from it.
      </p>
    );
  }
  return (
    <ul className="grid gap-1 text-sm">
      {pictures.map((picture) => (
        <li key={picture.assetId}>
          <a
            href={picture.url}
            target="_blank"
            rel="noreferrer"
            className="underline"
          >
            Picture for {MADE_FOR[picture.targetKind] ?? "something else"}
          </a>{" "}
          <span className="text-muted-foreground">
            {new Date(picture.createdAt).toLocaleDateString()} ·{" "}
            <code>{picture.assetId}</code>
          </span>
        </li>
      ))}
    </ul>
  );
}

/**
 * Spec 129 FR-032: the pictures painted from the reference picture a case is
 * about, and from the copies its takedown reached. The takedown leaves them
 * up; whoever handles the notice decides about each.
 */
export function CaseMadePictures({ caseId }: { caseId: string }) {
  const [pictures, setPictures] = useState<ModerationCasePicture[] | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    getModerationCasePictures(caseId)
      .then((found) => active && setPictures(found))
      .catch((err: unknown) => {
        if (active) {
          setError(
            err instanceof Error ? err.message : "Failed to load the pictures",
          );
        }
      });
    return () => {
      active = false;
    };
  }, [caseId]);

  return (
    <section
      className="grid gap-1"
      aria-label="Pictures made from it"
      data-testid="case-made-pictures"
    >
      <h4 className="text-sm font-medium">Pictures made from it</h4>
      <p className="text-xs text-muted-foreground">
        The takedown does not remove these.
      </p>
      {error ? (
        <p className="text-xs text-destructive">{error}</p>
      ) : pictures === null ? (
        <Loader label="Loading the pictures" />
      ) : (
        <MadePictures pictures={pictures} />
      )}
    </section>
  );
}
