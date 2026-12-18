import { useId, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import {
  adminFeaturesSnapshot,
  applyInstanceSettings,
  type AdminFeature,
} from "@/api/adminFeatures";
import { settingsApplied } from "../useInstanceSettings";
import { guidedSetupHref } from "../guided/guidedSetups";

/**
 * Spec 115 US2: one feature's switch, wherever it is drawn: on its card in
 * Features, and at the top of each section it owns (FR-017a).
 *
 * Switching asks first and says what will happen (the card's own `whenOn` or
 * `whenOff`), then writes through `applyInstanceSettings`, which also turns
 * on what the feature needs. What else it turned on is said afterwards
 * ("Also turned on: …"). A switch the environment fixed, or that something
 * locks off, offers no control and says why.
 */

function nameOf(id: string): string {
  return adminFeaturesSnapshot()?.find((f) => f.id === id)?.name ?? id;
}

export function FeatureSwitch({ feature }: { feature: AdminFeature }) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // T027: a feature switched on before anything of it was set up is offered
  // its guided setup, once, beside the notice.
  const [offerSetup, setOfferSetup] = useState(false);
  const effectId = useId();
  const next = !feature.on;

  const apply = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await applyInstanceSettings([
        { key: feature.switchKey, value: next ? "true" : "false" },
      ]);
      if (!result.applied) {
        setError(result.refusals.map((r) => r.reason).join(" "));
        return;
      }
      settingsApplied(result.settings);
      setConfirming(false);
      setOfferSetup(next && !feature.setupCompleted && !!feature.guidedSetup);
      setNotice(
        result.alsoTurnedOn.length > 0
          ? `Also turned on: ${result.alsoTurnedOn.map(nameOf).join(", ")}.`
          : `${feature.name} is ${next ? "on" : "off"}.`,
      );
    } catch (cause) {
      setError(
        cause instanceof Error ? cause.message : "The switch did not change.",
      );
    } finally {
      setBusy(false);
    }
  };

  const state = feature.on ? "On" : "Off";
  const testId = `feature-switch-${feature.id}`;

  if (feature.lockedOffBy) {
    return (
      <div className="grid gap-1" data-testid={testId} data-state="locked">
        <StatusBadge variant="warning">Off, locked</StatusBadge>
        <p className="text-sm text-muted-foreground">
          Turned off by <code>{feature.lockedOffBy}</code> in this instance's
          environment. Remove it and restart to switch this here.
        </p>
      </div>
    );
  }

  if (feature.source === "ENVIRONMENT") {
    return (
      <div className="grid gap-1" data-testid={testId} data-state="fixed">
        <StatusBadge variant={feature.on ? "success" : "info"}>
          {state}
        </StatusBadge>
        <p className="text-sm text-muted-foreground">
          Fixed by <code>{feature.fixedBy}</code> in this instance's
          environment.
        </p>
      </div>
    );
  }

  return (
    <div
      className="grid gap-2"
      data-testid={testId}
      data-state={feature.on ? "on" : "off"}
    >
      <div className="flex flex-wrap items-center gap-3">
        <StatusBadge variant={feature.on ? "success" : "info"}>
          {state}
        </StatusBadge>
        {!confirming ? (
          <Button
            variant={feature.on ? "secondary" : "primary"}
            size="sm"
            onClick={() => setConfirming(true)}
            data-testid={`${testId}-toggle`}
            aria-describedby={effectId}
          >
            {feature.on
              ? `Turn ${feature.name} off`
              : `Turn ${feature.name} on`}
          </Button>
        ) : null}
      </div>
      {feature.needsUnmet.length > 0 && !feature.on ? (
        <ul className="grid gap-1 text-sm text-muted-foreground">
          {feature.needsUnmet.map((need) => (
            <li key={need.capability}>
              Needs {need.capability}: {need.sentence}
            </li>
          ))}
        </ul>
      ) : null}
      <p id={effectId} className="sr-only">
        {next ? feature.whenOn : feature.whenOff}
      </p>
      {confirming ? (
        <div
          role="group"
          aria-label={`Confirm turning ${feature.name} ${next ? "on" : "off"}`}
          className="grid gap-2 rounded-lg border border-border p-3"
          data-testid={`${testId}-confirm`}
        >
          <p className="text-sm">{next ? feature.whenOn : feature.whenOff}</p>
          {next && feature.needs.length > 0 ? (
            <p className="text-sm text-muted-foreground">
              This also turns on: {feature.needs.map(nameOf).join(", ")}.
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button
              variant={next ? "primary" : "danger"}
              size="sm"
              disabled={busy}
              onClick={() => void apply()}
              data-testid={`${testId}-apply`}
              autoFocus
            >
              {next ? "Turn on" : "Turn off"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onClick={() => setConfirming(false)}
            >
              Cancel
            </Button>
          </div>
        </div>
      ) : null}
      <div aria-live="polite">
        {notice ? (
          <p className="text-sm" data-testid={`${testId}-notice`}>
            {notice}
          </p>
        ) : null}
        {offerSetup && feature.guidedSetup ? (
          <p className="text-sm" data-testid={`${testId}-guided`}>
            Nothing of it is set up yet.{" "}
            <Link
              className="underline"
              to={guidedSetupHref(feature.guidedSetup) ?? "/admin"}
            >
              Set it up step by step
            </Link>
          </p>
        ) : null}
        {error ? <StatusBadge variant="danger">{error}</StatusBadge> : null}
      </div>
    </div>
  );
}
