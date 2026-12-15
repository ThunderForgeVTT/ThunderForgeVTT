/**
 * Spec 107 US5: the library page opened from an AI assistant's import link.
 *
 * The link is redeemed once, on arrival, and taken out of the address. The
 * page then says which world the book is for; the ordinary import below does
 * the reading, in this browser. Once the book is in, it is recorded on the
 * link (so it counts in the assistant's usage) and offered to be switched on
 * in that world. A link that is not this person's, was used, or expired gets
 * a plain refusal and nothing else.
 */
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Link, useLocation, useNavigate } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";

import type { Compendium } from "@/api/compendium";
import { switchOn } from "@/pages/world/compendium/worldBooks";
import {
  attributeImport,
  readImportLink,
  redeemImportLink,
  withoutImportLink,
  type ImportLink,
  type RedeemedLink,
} from "./importLink";

type Stage =
  | { phase: "opening" }
  | { phase: "ready"; world: RedeemedLink }
  | { phase: "refused"; message: string }
  | { phase: "imported"; world: RedeemedLink; book: Compendium }
  | { phase: "switched"; world: RedeemedLink; book: Compendium };

export interface AssistantImport {
  /** What to show above the import; `null` without a link. */
  view: ReactNode;
  /** Call with the book an import just recorded. */
  imported: (book: Compendium) => void;
}

export function useAssistantImport(mayImport: boolean): AssistantImport {
  const location = useLocation();
  const navigate = useNavigate();
  const [link] = useState<ImportLink | null>(() =>
    readImportLink(location.search),
  );
  const [stage, setStage] = useState<Stage>({ phase: "opening" });
  const opened = useRef(false);

  useEffect(() => {
    if (!link || opened.current) return;
    opened.current = true;
    navigate(
      {
        pathname: location.pathname,
        search: withoutImportLink(location.search),
      },
      { replace: true },
    );
    redeemImportLink(link.token)
      .then((world) => setStage({ phase: "ready", world }))
      .catch((cause: unknown) =>
        setStage({
          phase: "refused",
          message:
            cause instanceof Error
              ? cause.message
              : "This import link could not be opened.",
        }),
      );
  }, [link, location.pathname, location.search, navigate]);

  const imported = useCallback(
    (book: Compendium) => {
      if (!link) return;
      setStage((now) =>
        now.phase === "ready"
          ? { phase: "imported", world: now.world, book }
          : now,
      );
      // Usage is the assistant's bookkeeping; a failure here does not undo
      // the person's import, so it is not shown as one.
      void attributeImport(link.token, book.id).catch(() => false);
    },
    [link],
  );

  if (!link) return { view: null, imported };

  return {
    imported,
    view: (
      <AssistantImportView
        stage={stage}
        mayImport={mayImport}
        onSwitchOn={(world, book) => {
          void switchOn(world.worldId, book.id).then(() =>
            setStage({ phase: "switched", world, book }),
          );
        }}
      />
    ),
  };
}

function AssistantImportView({
  stage,
  mayImport,
  onSwitchOn,
}: {
  stage: Stage;
  mayImport: boolean;
  onSwitchOn: (world: RedeemedLink, book: Compendium) => void;
}) {
  const box = "grid gap-2 rounded-md border p-4 text-sm";
  switch (stage.phase) {
    case "opening":
      return (
        <section className={box} data-testid="assistant-import" aria-busy>
          Opening your assistant's import link…
        </section>
      );
    case "refused":
      return (
        <section
          className={box}
          data-testid="assistant-import-refused"
          role="alert"
        >
          {stage.message}
        </section>
      );
    case "ready":
      return (
        <section className={box} data-testid="assistant-import">
          <p>
            Your assistant sent you here to import a book for{" "}
            <strong data-testid="assistant-import-world">
              {stage.world.worldName}
            </strong>
            .{" "}
            {mayImport
              ? "Choose the PDF below; it is read in this browser and stays on your account."
              : "Book import is not available on this instance."}
          </p>
        </section>
      );
    case "imported":
      return (
        <section className={box} data-testid="assistant-import">
          <p>
            <strong>{stage.book.bookTitle}</strong> is on your shelf. Switch it
            on in {stage.world.worldName} so your assistant can read it there.
          </p>
          <div>
            <Button
              data-testid="assistant-import-switch-on"
              onClick={() => onSwitchOn(stage.world, stage.book)}
            >
              Switch it on in {stage.world.worldName}
            </Button>
          </div>
        </section>
      );
    case "switched":
      return (
        <section
          className={box}
          data-testid="assistant-import-done"
          role="status"
        >
          <p>
            <strong>{stage.book.bookTitle}</strong> is on in{" "}
            <Link to={`/world/${stage.world.worldId}`}>
              {stage.world.worldName}
            </Link>
            . Your assistant can read it now.
          </p>
        </section>
      );
  }
}
