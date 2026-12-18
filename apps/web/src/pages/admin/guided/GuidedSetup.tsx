import { useMemo, useRef, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { applyInstanceSettings, type ApplyRefusal } from "@/api/adminFeatures";
import { testCandidateStorage } from "@/api/admin";
import type { ResolvedSetting } from "@/api/instanceSettings";
import { sendTestMail } from "@/api/mail";
import { settingLabel } from "@/services/instanceSetup";
import { SettingField } from "@/pages/setup/steps/SettingField";
import { asRequiredSetting } from "../components/InstanceSettingsPanel";
import { SettingPreview } from "../effects/Previews";
import { settingEffect } from "../effects/settingEffects";
import { settingsApplied, useInstanceSettings } from "../useInstanceSettings";
import {
  candidateOf,
  changesToApply,
  initialValues,
  refusalsByStep,
  reviewLines,
  validateGuidedStep,
  type Values,
} from "./guidedLogic";
import type { GuidedSetupDefinition, GuidedStep } from "./guidedSetups";

/**
 * Spec 115 US4: a guided setup, one thing per step, then a review and one
 * Apply (FR-018 to FR-022). Nothing is written before Apply; leaving part-way
 * leaves the instance as it was. A refusal brings the operator back to the
 * step that holds it.
 */
export function GuidedSetup({
  definition,
  onClose,
}: {
  definition: GuidedSetupDefinition;
  onClose: () => void;
}) {
  const { settings, error } = useInstanceSettings();
  if (!settings) {
    return error ? (
      <StatusBadge variant="danger">{error}</StatusBadge>
    ) : (
      <Loader label="Loading settings" />
    );
  }
  return (
    <GuidedFlow definition={definition} settings={settings} onClose={onClose} />
  );
}

type Stage =
  | { kind: "step"; index: number }
  | { kind: "test" }
  | { kind: "review" }
  | { kind: "done"; summary: string; alsoTurnedOn: string[] };

function GuidedFlow({
  definition,
  settings,
  onClose,
}: {
  definition: GuidedSetupDefinition;
  settings: readonly ResolvedSetting[];
  onClose: () => void;
}) {
  // Read once: the flow works on its own copy, so a save elsewhere does not
  // change what the operator is part-way through typing.
  const [values, setValues] = useState<Values>(() =>
    initialValues(definition, settings),
  );
  const [stage, setStage] = useState<Stage>({ kind: "step", index: 0 });
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [unplaced, setUnplaced] = useState<ApplyRefusal[]>([]);
  const [busy, setBusy] = useState(false);
  const [applyError, setApplyError] = useState<string | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);

  const stageCount = definition.steps.length + (definition.test ? 1 : 0) + 1;
  const position =
    stage.kind === "step"
      ? stage.index
      : stage.kind === "test"
        ? definition.steps.length
        : stageCount - 1;

  const go = (next: Stage) => {
    setStage(next);
    // The step's heading takes focus, so a screen reader hears where it is.
    requestAnimationFrame(() => headingRef.current?.focus());
  };

  const afterSteps = (): Stage =>
    definition.test ? { kind: "test" } : { kind: "review" };

  const next = () => {
    if (stage.kind === "step") {
      const step = definition.steps[stage.index];
      const found = validateGuidedStep(step, settings, values);
      setErrors(found);
      if (Object.keys(found).length > 0) return;
      go(
        stage.index + 1 < definition.steps.length
          ? { kind: "step", index: stage.index + 1 }
          : afterSteps(),
      );
    } else if (stage.kind === "test") {
      go({ kind: "review" });
    }
  };

  const back = () => {
    setErrors({});
    if (stage.kind === "step" && stage.index > 0) {
      go({ kind: "step", index: stage.index - 1 });
    } else if (stage.kind === "test") {
      go({ kind: "step", index: definition.steps.length - 1 });
    } else if (stage.kind === "review") {
      go(afterSteps().kind === "test" ? { kind: "test" } : lastStep());
    }
  };
  const lastStep = (): Stage => ({
    kind: "step",
    index: definition.steps.length - 1,
  });

  const apply = async () => {
    setBusy(true);
    setApplyError(null);
    try {
      const result = await applyInstanceSettings(
        changesToApply(definition, settings, values),
      );
      if (!result.applied) {
        const placed = refusalsByStep(definition, result.refusals);
        setUnplaced(placed.unplaced);
        const first = [...placed.byStep.keys()].sort((a, b) => a - b)[0];
        if (first !== undefined) {
          setErrors(placed.byStep.get(first) ?? {});
          go({ kind: "step", index: first });
        }
        return;
      }
      settingsApplied(result.settings);
      go({
        kind: "done",
        summary: definition.summary(values),
        alsoTurnedOn: result.alsoTurnedOn,
      });
    } catch (cause) {
      setApplyError(
        cause instanceof Error ? cause.message : "Apply did not go through.",
      );
    } finally {
      setBusy(false);
    }
  };

  const title =
    stage.kind === "step"
      ? definition.steps[stage.index].title
      : stage.kind === "test"
        ? "Try it"
        : stage.kind === "review"
          ? "Review and apply"
          : "Done";

  return (
    <Card
      surface="parchment"
      className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-4 p-6"
      data-testid={`guided-setup-${definition.id}`}
      data-stage={stage.kind}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          {definition.title}
          {stage.kind !== "done"
            ? ` · step ${position + 1} of ${stageCount}`
            : null}
        </p>
        {stage.kind !== "done" ? (
          <Button
            variant="ghost"
            size="sm"
            onClick={onClose}
            data-testid="guided-leave"
          >
            Leave without saving
          </Button>
        ) : null}
      </div>
      <h3
        ref={headingRef}
        tabIndex={-1}
        className="text-lg font-semibold outline-none"
        data-testid="guided-step-title"
      >
        {title}
      </h3>

      {stage.kind === "step" ? (
        <StepBody
          step={definition.steps[stage.index]}
          settings={settings}
          values={values}
          errors={errors}
          onChange={(key, value) => {
            setValues((current) => ({ ...current, [key]: value }));
            setErrors(({ [key]: _gone, ...rest }) => rest);
          }}
          onPreset={(preset) =>
            setValues((current) => ({ ...current, ...preset }))
          }
        />
      ) : null}

      {stage.kind === "test" && definition.test ? (
        <TestBody
          test={definition.test}
          candidate={candidateOf(definition, values)}
        />
      ) : null}

      {stage.kind === "review" ? (
        <ReviewBody
          lines={reviewLines(definition, settings, values)}
          unplaced={unplaced}
          applyError={applyError}
        />
      ) : null}

      {stage.kind === "done" ? (
        <div
          className="grid gap-3"
          data-testid="guided-done"
          aria-live="polite"
        >
          <p>{stage.summary}</p>
          {stage.alsoTurnedOn.length > 0 ? (
            <p className="text-sm text-muted-foreground">
              Also turned on: {stage.alsoTurnedOn.join(", ")}.
            </p>
          ) : null}
          <div>
            <Button size="sm" onClick={onClose} data-testid="guided-close">
              Close
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-wrap gap-2">
          {position > 0 ? (
            <Button
              variant="secondary"
              size="sm"
              onClick={back}
              disabled={busy}
              data-testid="guided-back"
            >
              Back
            </Button>
          ) : null}
          {stage.kind === "review" ? (
            <Button
              size="sm"
              onClick={() => void apply()}
              disabled={
                busy || reviewLines(definition, settings, values).length === 0
              }
              data-testid="guided-apply"
            >
              {busy ? "Applying…" : "Apply"}
            </Button>
          ) : (
            <Button size="sm" onClick={next} data-testid="guided-next">
              Next
            </Button>
          )}
        </div>
      )}
    </Card>
  );
}

function StepBody({
  step,
  settings,
  values,
  errors,
  onChange,
  onPreset,
}: {
  step: GuidedStep;
  settings: readonly ResolvedSetting[];
  values: Values;
  errors: Record<string, string>;
  onChange: (key: string, value: string) => void;
  onPreset: (values: Readonly<Record<string, string>>) => void;
}) {
  const [presetId, setPresetId] = useState("");
  const preset = step.presets?.find((p) => p.id === presetId);
  return (
    <div className="grid gap-4">
      <p className="max-w-[70ch] text-muted-foreground">{step.why}</p>
      {step.presets ? (
        <label className="grid gap-1 text-sm">
          <span className="font-medium">Provider</span>
          <select
            className="flex h-10 w-full rounded-lg border border-input bg-transparent px-2.5 py-2 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
            value={presetId}
            data-testid="guided-preset"
            onChange={(event) => {
              setPresetId(event.target.value);
              const chosen = step.presets?.find(
                (p) => p.id === event.target.value,
              );
              if (chosen) onPreset(chosen.values);
            }}
          >
            <option value="">Choose a provider…</option>
            {step.presets.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
          {preset?.note ? (
            <span className="text-muted-foreground">{preset.note}</span>
          ) : null}
        </label>
      ) : null}
      {step.keys.map((key) => {
        const setting = settings.find((s) => s.key === key);
        if (!setting) return null;
        if (!setting.editable) {
          // FR-019: a value the environment fixed is shown, not asked.
          return (
            <div
              key={key}
              className="grid gap-1 text-sm"
              data-testid={`guided-fixed-${key}`}
            >
              <span className="font-medium">{settingLabel(key)}</span>
              <span className="text-muted-foreground">
                {setting.secretState
                  ? setting.secretState === "SET"
                    ? "Set"
                    : "Not set"
                  : (setting.value ?? "Not set")}
                {" · "}Fixed by {setting.fixedBy ?? "the environment"}
              </span>
            </div>
          );
        }
        const value = values[key] ?? "";
        const effect = settingEffect(key, value, values);
        return (
          <div key={key} className="grid gap-2">
            <SettingField
              setting={asRequiredSetting(setting)}
              value={value}
              error={errors[key]}
              onChange={onChange}
            />
            {effect ? (
              <p
                className="text-sm text-muted-foreground"
                aria-live="polite"
                data-testid={`guided-effect-${key}`}
              >
                {effect}
              </p>
            ) : null}
            <SettingPreview settingKey={key} value={value} />
          </div>
        );
      })}
    </div>
  );
}

function TestBody({
  test,
  candidate,
}: {
  test: "mail" | "storage";
  candidate: { key: string; value: string | null }[];
}) {
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; reason: string } | null>(
    null,
  );

  const run = async () => {
    setBusy(true);
    setResult(null);
    try {
      if (test === "mail") {
        const outcome = await sendTestMail(to, candidate);
        setResult({
          ok: outcome.delivered,
          reason: outcome.delivered
            ? `A test message went to ${to}.`
            : (outcome.reason ?? "The message was not sent."),
        });
      } else {
        const report = await testCandidateStorage(candidate);
        setResult({
          ok: report.reachable,
          reason: report.reachable
            ? `The bucket ${report.bucket} at ${report.endpoint} answered.`
            : (report.detail ?? `${report.endpoint} did not answer.`),
        });
      }
    } catch (cause) {
      setResult({
        ok: false,
        reason: cause instanceof Error ? cause.message : "The test failed.",
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="grid gap-3">
      <p className="max-w-[70ch] text-muted-foreground">
        {test === "mail"
          ? "Send a message with what you entered, before anything is saved. Nothing changes on this instance until you apply."
          : "Reach the store with what you entered, before anything is saved. Nothing changes on this instance until you apply."}
      </p>
      {test === "mail" ? (
        <label className="grid gap-1 text-sm">
          <span className="font-medium">Send the test to</span>
          <Input
            type="email"
            value={to}
            onChange={(event) => setTo(event.target.value)}
            data-testid="guided-test-to"
            autoComplete="email"
          />
        </label>
      ) : null}
      <div>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => void run()}
          disabled={busy || (test === "mail" && to.trim() === "")}
          data-testid="guided-test-run"
        >
          {busy ? "Testing…" : test === "mail" ? "Send a test" : "Test it"}
        </Button>
      </div>
      {result ? (
        <p
          role="status"
          data-testid="guided-test-result"
          data-ok={result.ok ? "true" : "false"}
          className={result.ok ? "text-sm" : "text-sm text-destructive"}
        >
          {result.reason}
        </p>
      ) : null}
      <p className="text-sm text-muted-foreground">
        Testing is optional. You can go on to the review without it.
      </p>
    </div>
  );
}

function ReviewBody({
  lines,
  unplaced,
  applyError,
}: {
  lines: ReturnType<typeof reviewLines>;
  unplaced: ApplyRefusal[];
  applyError: string | null;
}) {
  const empty = useMemo(() => lines.length === 0, [lines]);
  return (
    <div className="grid gap-3">
      {empty ? (
        <p data-testid="guided-review-empty">
          Nothing would change: every value is already as entered.
        </p>
      ) : (
        <>
          <p className="text-muted-foreground">
            Apply makes every change below at once, or none of them.
          </p>
          <ul className="grid gap-2" data-testid="guided-review">
            {lines.map((line) => (
              <li
                key={line.key}
                className="grid gap-0.5 rounded-lg border border-border p-3 text-sm"
                data-testid={`guided-review-${line.key}`}
              >
                <span className="font-medium">{settingLabel(line.key)}</span>
                <span className="[overflow-wrap:anywhere] text-muted-foreground">
                  {line.before} → {line.after}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
      {unplaced.map((refusal) => (
        <StatusBadge key={refusal.key} variant="danger">
          {refusal.reason}
        </StatusBadge>
      ))}
      {applyError ? (
        <StatusBadge variant="danger">{applyError}</StatusBadge>
      ) : null}
    </div>
  );
}
