import { useCallback, useEffect, useRef, useState } from "react";
import { getPendingOffers, resolveOffer } from "@/api/attacks";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  startPlayPanelEventSync,
  subscribeToWorldEvents,
} from "@/engine/world/sync";
import type { OfferRecord } from "@/types/attack";
import { offerQuestion, offerSubject, partLines } from "./offerText";

export interface OfferPromptProps {
  worldId: string;
  isGm: boolean;
}

/**
 * "Take 5 damage?" (spec 046 decision 1, FR-005, FR-008, FR-009).
 *
 * Nobody is told by the software that they have been hit: a hit arrives here
 * as an offer, for whoever controls the creature, and they take it or they do
 * not. An offer waits, so this reads `pendingOffers` on load as well as on
 * event 30: a player who was away comes back to what is waiting for them.
 *
 * A Game Master is sent every pending offer in the world and may resolve any
 * of them for the player it belongs to. Whether that was on the player's
 * behalf is the server's to decide and to record; the table sees it in the
 * attack log.
 */
export function OfferPrompt({ worldId, isGm }: OfferPromptProps) {
  const [offers, setOffers] = useState<OfferRecord[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const section = useRef<HTMLElement>(null);
  // Set when the offer just resolved had focus: its buttons are gone, so
  // focus moves to the next offer's rather than falling to the page.
  const refocus = useRef(false);

  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    section.current
      ?.querySelector<HTMLElement>('[data-testid="offer-take"]')
      ?.focus();
  }, [offers, busy]);

  const reload = useCallback(() => {
    getPendingOffers(worldId)
      .then((pending) => setOffers(pending.filter((o) => o.mayResolve)))
      .catch(() => undefined);
  }, [worldId]);

  useEffect(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    return startPlayPanelEventSync(
      { onOfferChanged: () => reload() },
      subscribeToWorldEvents(worldId),
    );
  }, [worldId, reload]);

  const resolve = async (offer: OfferRecord, take: boolean) => {
    // Read before the buttons are disabled, which takes focus from them.
    const hadFocus = section.current?.contains(document.activeElement) ?? false;
    setBusy(offer.id);
    setError(null);
    try {
      await resolveOffer(offer.id, take);
      setOffers((current) => current.filter((o) => o.id !== offer.id));
      refocus.current = hadFocus;
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Resolving the offer failed",
      );
      reload();
    } finally {
      setBusy(null);
    }
  };

  // Always mounted, so an offer arriving is announced: a live region that
  // appears with its content is often not read at all.
  const waiting =
    offers.length === 0
      ? ""
      : offers.length === 1
        ? "1 offer waiting"
        : `${offers.length} offers waiting`;
  const announcement = (
    <p role="status" className="sr-only" data-testid="offer-announcement">
      {waiting}
    </p>
  );

  if (offers.length === 0 && !error) return announcement;

  return (
    <>
      {announcement}
      <section
        ref={section}
        aria-label={isGm ? "Pending offers" : "Offers for you"}
        data-testid="offer-prompt"
        className="pointer-events-auto grid gap-2 rounded-lg border border-amber-500/60 bg-background/95 p-2 text-sm shadow-lg backdrop-blur"
      >
        <h2 className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
          {isGm ? "Pending offers" : "Offers for you"}
        </h2>
        <ul className="grid gap-2">
          {offers.map((offer) => {
            const question = offerQuestion(offer);
            const subject = offerSubject(offer);
            return (
              <li
                key={offer.id}
                data-testid="offer-row"
                data-offer-id={offer.id}
                className="grid gap-1"
              >
                <span data-testid="offer-question">{question}</span>
                {partLines(offer.parts).map((line) => (
                  <span
                    key={line}
                    className="text-xs text-muted-foreground"
                    data-testid="offer-adjustment"
                  >
                    {line}
                  </span>
                ))}
                <div className="flex gap-2">
                  <Button
                    type="button"
                    size="sm"
                    disabled={busy !== null}
                    onClick={() => void resolve(offer, true)}
                    data-testid="offer-take"
                    aria-label={`Take ${subject}`}
                  >
                    Take
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    disabled={busy !== null}
                    onClick={() => void resolve(offer, false)}
                    data-testid="offer-decline"
                    aria-label={`Decline ${subject}`}
                  >
                    Decline
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
        {error ? (
          <p
            role="alert"
            className="text-xs text-destructive"
            data-testid="offer-error"
          >
            {error}
          </p>
        ) : null}
      </section>
    </>
  );
}
