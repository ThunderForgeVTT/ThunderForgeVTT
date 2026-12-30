import { useCallback, useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import {
  approveSharedRequest,
  declineSharedRequest,
  fetchPendingSharedRequests,
  type PendingSharedRequest,
} from "@/api/connectionSharing";
import { TARGET_KIND_WORDS } from "./shareWords";

/** How often the list asks again while shown. */
export const WAITING_POLL_MS = 10_000;

/** A decline's reason, at most (the server refuses longer). */
export const REASON_MAX = 300;

const dateTime = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Spec 125 US2 (contracts/ui.md): requests through the person's shared
 * generators that wait for their decision. Shown only while there is one.
 * The only place a sharer reads a member's description (FR-050), and only
 * while it waits for them.
 */
export function WaitingForYouSection() {
  const [pending, setPending] = useState<PendingSharedRequest[]>([]);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setPending(await fetchPendingSharedRequests());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    const load = () => {
      if (typeof document !== "undefined" && document.hidden) return;
      fetchPendingSharedRequests()
        .then((p) => live && setPending(p))
        .catch(() => undefined);
    };
    load();
    const timer = setInterval(load, WAITING_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);

  if (pending.length === 0 && !error) return null;
  return (
    <section
      aria-labelledby="shared-requests-waiting-heading"
      data-testid="shared-requests-waiting"
      className="grid min-w-0 gap-3"
    >
      <h2
        id="shared-requests-waiting-heading"
        className="text-xl font-semibold"
      >
        Waiting for you
      </h2>
      <p className="max-w-[65ch] text-sm text-muted-foreground">
        Members asked your shared generator for these pictures. Approve one to
        make it, or decline it; one left a day lapses.
      </p>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <ul className="grid gap-3">
        {pending.map((request) => (
          <li key={request.id}>
            <WaitingRequest request={request} onDecided={refetch} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function WaitingRequest({
  request,
  onDecided,
}: {
  request: PendingSharedRequest;
  onDecided: () => Promise<void>;
}) {
  const [declining, setDeclining] = useState(false);
  const [reason, setReason] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const tooLong = reason.length > REASON_MAX;

  const decide = async (action: () => Promise<unknown>) => {
    setRefusal(null);
    setBusy(true);
    try {
      await action();
      await onDecided();
    } catch (e) {
      setRefusal(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const reasonId = `shared-request-reason-${request.id}`;
  return (
    <Card
      surface="stone"
      className="grid min-w-0 gap-2 p-4"
      data-testid={`shared-request-${request.id}`}
    >
      <p className="text-sm font-medium [overflow-wrap:anywhere]">
        {request.askerName} asked for a picture of {request.targetLabel} (
        {TARGET_KIND_WORDS[request.target.kind]}
        {request.target.role ? `, ${request.target.role}` : ""}) in{" "}
        {request.world.name}
      </p>
      <blockquote
        className="border-l-2 border-border pl-3 text-sm [overflow-wrap:anywhere] whitespace-pre-wrap"
        data-testid={`shared-request-prompt-${request.id}`}
      >
        {request.prompt}
      </blockquote>
      {request.negativePrompt ? (
        <p className="text-sm text-muted-foreground [overflow-wrap:anywhere]">
          Leave out: {request.negativePrompt}
        </p>
      ) : null}
      {request.referenceCount > 0 ? (
        <p
          className="text-sm text-muted-foreground"
          data-testid={`shared-request-references-${request.id}`}
        >
          {request.referenceCount === 1
            ? "Comes with a reference picture"
            : `Comes with ${request.referenceCount} reference pictures`}
          , sent to your generator if you approve.
        </p>
      ) : null}
      <p className="text-xs text-muted-foreground">
        Lapses {dateTime.format(new Date(request.lapsesAt))}
      </p>
      {declining ? (
        <div className="grid gap-1">
          <Label htmlFor={reasonId}>Reason (optional, they see it)</Label>
          <Input
            id={reasonId}
            data-testid={`shared-request-reason-${request.id}`}
            value={reason}
            maxLength={REASON_MAX + 50}
            onChange={(e) => setReason(e.target.value)}
            aria-invalid={tooLong}
          />
          {tooLong ? (
            <p className="text-xs text-destructive">
              At most {REASON_MAX} characters.
            </p>
          ) : null}
        </div>
      ) : null}
      {refusal ? (
        <p role="alert" className="text-sm text-destructive">
          {refusal}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {declining ? (
          <>
            <Button
              variant="danger"
              className="min-h-11"
              disabled={busy || tooLong}
              data-testid={`shared-request-decline-confirm-${request.id}`}
              onClick={() =>
                void decide(() =>
                  declineSharedRequest(request.id, reason.trim() || null),
                )
              }
            >
              Decline
            </Button>
            <Button
              variant="secondary"
              className="min-h-11"
              disabled={busy}
              onClick={() => setDeclining(false)}
            >
              Back
            </Button>
          </>
        ) : (
          <>
            <Button
              className="min-h-11"
              disabled={busy}
              data-testid={`shared-request-approve-${request.id}`}
              onClick={() =>
                void decide(() => approveSharedRequest(request.id))
              }
            >
              Approve
            </Button>
            <Button
              variant="secondary"
              className="min-h-11"
              disabled={busy}
              data-testid={`shared-request-decline-${request.id}`}
              onClick={() => setDeclining(true)}
            >
              Decline…
            </Button>
          </>
        )}
      </div>
    </Card>
  );
}

export default WaitingForYouSection;
