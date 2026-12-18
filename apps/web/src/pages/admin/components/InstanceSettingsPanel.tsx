import { useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import {
  fetchSettingChanges,
  updateInstanceSetting,
  type ResolvedSetting,
  type SettingChange,
} from "@/api/instanceSettings";
import { ADMIN_SECTIONS } from "./adminSections";
import { settingSaved, useInstanceSettings } from "../useInstanceSettings";
import {
  settingLabel,
  slugify,
  type RequiredSetting,
} from "@/services/instanceSetup";
import { SettingField } from "@/pages/setup/steps/SettingField";
import { settingEffect } from "../effects/settingEffects";
import { SettingPreview } from "../effects/Previews";

function EffectLine({
  settingKey,
  value,
}: {
  settingKey: string;
  value: string;
}) {
  const effect = settingEffect(settingKey, value);
  return effect ? (
    <p
      className="text-sm text-muted-foreground"
      aria-live="polite"
      data-testid={`setting-effect-${settingKey}`}
    >
      {effect}
    </p>
  ) : null;
}

/**
 * Spec 040 US2/US3: every declared setting, where its value came from, and who
 * changed it.
 *
 * # It renders through the wizard's field, on purpose
 *
 * `SettingField` already draws a declaration from its `kind`, and the setup
 * wizard already decides what a group is called. Drawing a second set of
 * fields here would mean a new declaration renders in one surface and not the
 * other — which is the shape of every defect this spec's session found: two
 * halves, each correct, disagreeing at the join. The adapter below is the
 * whole of the difference between the two surfaces' types.
 *
 * # What it refuses to restate
 *
 * Whether a field may be edited is `editable`, from the server, and nothing
 * here recomputes it from `source`. FR-009's rule is that a fixed field is not
 * offered *and says which variable fixed it* — a greyed-out box with no reason
 * is the thing the requirement exists to stop, so a fixed setting renders its
 * value and its variable and no control at all.
 *
 * # Secrets
 *
 * A secret's value never arrives. It is "Set" or "Not set", an empty box, and
 * a hint saying blank keeps what is stored — there is no masked form and no
 * length anywhere on this screen (FR-023). Clearing one is a separate,
 * deliberate button, because an accidental empty save must not erase a
 * credential.
 *
 * # GitHub applications are not here
 *
 * Those nine keys have their own panel, which resolves an application *whole*
 * — a client ID from one registration with a key from another authenticates
 * as a bad key (FR-021). Offering the same keys here one at a time would put
 * back exactly the field-at-a-time write that rule forbids, so this panel
 * points at that one instead of duplicating it.
 */

const GITHUB_GROUP = "GitHub applications";

/** The one place the two surfaces' types are reconciled. */
export function asRequiredSetting(setting: ResolvedSetting): RequiredSetting {
  return {
    key: setting.key,
    kind: setting.kind,
    satisfied: setting.secretState
      ? setting.secretState === "SET"
      : Boolean(setting.value),
    source: setting.source,
    fixed_by: setting.fixedBy,
    requirement: setting.requirement,
    value: setting.value,
    group: setting.group,
    what_to_set: setting.whatToSet,
    capability: setting.capability,
    options: setting.enumOptions,
    default_value: setting.defaultValue ?? null,
    secret: setting.secretState !== null,
  };
}

function sourceLabel(setting: ResolvedSetting): string {
  switch (setting.source) {
    case "ENVIRONMENT":
      return `Fixed by ${setting.fixedBy ?? "the environment"}`;
    case "INSTANCE":
      return "Set on this instance";
    default:
      return "Default";
  }
}

/**
 * One row of a setting's history (T032).
 *
 * Split out so it can be rendered on its own in a test: this surface has no
 * jsdom, so anything only reachable behind a click is only reachable behind a
 * mount. The redacted rendering is the one that matters — a secret's history
 * says a change happened and refuses to say what to, and it must not read as
 * "it was set to nothing".
 */
export function SettingChangeRow({
  settingKey,
  change,
}: {
  settingKey: string;
  change: SettingChange;
}) {
  return (
    <div
      className="grid gap-0.5 text-sm"
      data-testid={`instance-setting-change-${settingKey}`}
      data-redacted={change.redacted ? "true" : "false"}
    >
      <p className="text-muted-foreground">
        {new Date(change.changedAt).toLocaleString()} ·{" "}
        {change.changedBy ?? "the instance itself"} · {change.source}
      </p>
      {change.redacted ? (
        <p data-testid="redacted-change">
          A secret was changed. Its values are not recorded.
        </p>
      ) : (
        <p>
          <span className="text-muted-foreground">
            {change.previousValue ?? "unset"}
          </span>{" "}
          → {change.newValue ?? "unset"}
        </p>
      )}
    </div>
  );
}

/**
 * Spec 088 US7: a row inside a form that saves for it. The form holds the
 * draft and the save; the row draws the field, its Clear, and what the form
 * says about this key. There is no per-row Save in this mode.
 */
export interface SettingRowForm {
  draft: string;
  dirty: boolean;
  /** The client's own check, or the server's refusal of the last save. */
  error: string | null;
  /** "Saved." or "Cleared.", after a save that took this key. */
  notice: string | null;
  busy: boolean;
  onChange: (value: string) => void;
  onClear: () => void;
}

interface SettingRowProps {
  setting: ResolvedSetting;
  onSaved?: (updated: ResolvedSetting) => void;
  form?: SettingRowForm;
}

export function SettingRow({ setting, onSaved, form }: SettingRowProps) {
  const isSecret = setting.secretState !== null;
  const base = isSecret ? "" : (setting.value ?? "");
  const [draft, setDraft] = useState(base);
  // Spec 088 FR-055: while the row is clean its draft follows the `setting`
  // prop, so a reload never leaves a stale value in the box. A draft the
  // admin has changed is theirs, and is kept.
  const [seen, setSeen] = useState(base);
  if (seen !== base) {
    setSeen(base);
    if (draft === seen) {
      setDraft(base);
    }
  }
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [history, setHistory] = useState<SettingChange[] | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);

  const write = async (value: string | null) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const updated = await updateInstanceSetting(setting.key, value);
      onSaved?.(updated);
      setDraft(updated.secretState !== null ? "" : (updated.value ?? ""));
      setNotice(value === null ? "Cleared." : "Saved.");
      // The history on screen is now a version behind the value above it.
      if (historyOpen) {
        setHistory(await fetchSettingChanges(setting.key));
      }
    } catch (caught) {
      setError(
        caught instanceof Error ? caught.message : "The change was refused.",
      );
    } finally {
      setBusy(false);
    }
  };

  const toggleHistory = async () => {
    const next = !historyOpen;
    setHistoryOpen(next);
    if (next && history === null) {
      try {
        setHistory(await fetchSettingChanges(setting.key));
      } catch (caught) {
        setError(
          caught instanceof Error
            ? caught.message
            : "The change history could not be read.",
        );
      }
    }
  };

  return (
    <div
      // The anchor readiness and mail link to. `scroll-mt` keeps the row
      // clear of the sticky header a deep link would otherwise hide it under.
      id={`setting-${setting.key}`}
      className="grid scroll-mt-24 gap-2 rounded-lg border border-border bg-secondary/40 p-4"
      data-testid={`instance-setting-${setting.key}`}
      data-source={setting.source}
      data-editable={setting.editable ? "true" : "false"}
    >
      {setting.editable ? (
        <>
          <SettingField
            setting={asRequiredSetting(setting)}
            value={form ? form.draft : draft}
            onChange={(_key, value) =>
              form ? form.onChange(value) : setDraft(value)
            }
          />
          {/* Spec 115 FR-021: what this value will do, as it is typed. */}
          <EffectLine
            settingKey={setting.key}
            value={form ? form.draft : draft}
          />
          {/* FR-025: what people will see, before it is saved. */}
          <SettingPreview
            settingKey={setting.key}
            value={form ? form.draft : draft}
          />
        </>
      ) : (
        <div className="grid gap-1">
          <p className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            {settingLabel(setting.key)}
          </p>
          <p data-testid={`instance-setting-value-${setting.key}`}>
            {isSecret
              ? setting.secretState === "SET"
                ? "Set"
                : "Not set"
              : (setting.value ?? "Not set")}
          </p>
          {/* FR-009: never a disabled box with no explanation. */}
          <StatusBadge variant="info">
            {setting.fixedBy
              ? `Fixed by ${setting.fixedBy}. Unset that variable to edit it here.`
              : "This value is written through another surface, which keeps its own record."}
          </StatusBadge>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <span
          className="text-sm text-muted-foreground"
          data-testid={`instance-setting-source-${setting.key}`}
        >
          {sourceLabel(setting)}
        </span>
        {isSecret ? (
          <StatusBadge
            variant={setting.secretState === "SET" ? "success" : "warning"}
          >
            {setting.secretState === "SET" ? "Set" : "Not set"}
          </StatusBadge>
        ) : null}
        {setting.undecryptable ? (
          <StatusBadge variant="danger">
            Stored, but unreadable — the instance secret changed since it was
            written. Set it again.
          </StatusBadge>
        ) : null}
        {form?.dirty ? (
          <StatusBadge
            variant="warning"
            data-testid={`instance-setting-dirty-${setting.key}`}
          >
            Not saved yet
          </StatusBadge>
        ) : null}
      </div>

      {setting.editable ? (
        <div className="flex flex-wrap gap-2">
          {form ? null : (
            <Button
              type="button"
              variant="secondary"
              icon="quill"
              disabled={busy}
              onClick={() => void write(draft)}
              data-testid={`instance-setting-save-${setting.key}`}
            >
              {busy ? "Saving..." : "Save"}
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            disabled={form ? form.busy : busy}
            onClick={() => (form ? form.onClear() : void write(null))}
            data-testid={`instance-setting-clear-${setting.key}`}
          >
            Clear
          </Button>
          <Button
            type="button"
            variant="ghost"
            onClick={() => void toggleHistory()}
            data-testid={`instance-setting-history-toggle-${setting.key}`}
          >
            {historyOpen ? "Hide history" : "History"}
          </Button>
        </div>
      ) : (
        <div>
          <Button
            type="button"
            variant="ghost"
            onClick={() => void toggleHistory()}
            data-testid={`instance-setting-history-toggle-${setting.key}`}
          >
            {historyOpen ? "Hide history" : "History"}
          </Button>
        </div>
      )}

      {(form?.error ?? error) ? (
        <StatusBadge variant="danger">{form?.error ?? error}</StatusBadge>
      ) : null}
      {(form ? form.notice : notice) ? (
        <StatusBadge variant="success">
          {form ? form.notice : notice}
        </StatusBadge>
      ) : null}

      {historyOpen ? (
        <div
          className="grid gap-2 rounded-lg border border-border/60 p-3"
          data-testid={`instance-setting-history-${setting.key}`}
        >
          {history === null ? (
            <p className="text-muted-foreground">Reading the history...</p>
          ) : history.length === 0 ? (
            <p className="text-muted-foreground">
              This setting has not been changed through the settings surface.
            </p>
          ) : (
            history.map((change, index) => (
              <SettingChangeRow
                key={`${change.changedAt}-${index}`}
                settingKey={setting.key}
                change={change}
              />
            ))
          )}
        </div>
      ) : null}
    </div>
  );
}

/**
 * The group a link points at, and the one every other surface links with.
 *
 * Exported because readiness and mail both send an operator *to a setting*,
 * and a second copy of `slugify(group)` in either of them is a second place
 * for the link and the page to disagree about what "Copyright notices" is
 * called in a URL.
 */
export function groupSlug(group: string): string {
  return slugify(group);
}

/** `/admin/instance?group=…`, for a link that should land on one group. */
export function instanceGroupPath(group: string): string {
  return `/admin/instance?group=${groupSlug(group)}`;
}

const SOURCES = ["ENVIRONMENT", "INSTANCE", "DEFAULT"] as const;
const SOURCE_WORDS: Record<string, string> = {
  ENVIRONMENT: "Environment",
  INSTANCE: "Set here",
  DEFAULT: "Default",
};

/**
 * Spec 115 US3 (FR-007): All settings, the audit view. Every setting with its
 * source, filterable by section, by source and by "not set", each linking to
 * the section it lives in, where it is changed in context.
 */
export function InstanceSettingsPanel() {
  const { settings, error } = useInstanceSettings();
  const [section, setSection] = useState("");
  const [source, setSource] = useState("");
  const [unsetOnly, setUnsetOnly] = useState(false);

  const visible = useMemo(
    () =>
      (settings ?? []).filter(
        (setting) =>
          setting.group !== GITHUB_GROUP &&
          (!section || setting.section === section) &&
          (!source || setting.source === source) &&
          (!unsetOnly || !asRequiredSetting(setting).satisfied),
      ),
    [settings, section, source, unsetOnly],
  );

  if (error && !settings) {
    return <StatusBadge variant="danger">{error}</StatusBadge>;
  }
  if (!settings) {
    return <p className="text-muted-foreground">Reading this instance...</p>;
  }

  const sections = ADMIN_SECTIONS.filter((entry) =>
    settings.some((setting) => setting.section === entry.id),
  );
  const home = (id: string) => ADMIN_SECTIONS.find((entry) => entry.id === id);

  return (
    <div className="grid gap-4" data-testid="instance-settings-panel">
      <div
        className="flex flex-wrap items-end gap-3"
        role="group"
        aria-label="Filter settings"
      >
        <label className="grid gap-1 text-sm">
          Section
          <select
            className="rounded-md border border-border bg-background px-2 py-1.5"
            value={section}
            onChange={(event) => setSection(event.target.value)}
            data-testid="all-settings-section-filter"
          >
            <option value="">Every section</option>
            {sections.map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.label}
              </option>
            ))}
          </select>
        </label>
        <label className="grid gap-1 text-sm">
          Source
          <select
            className="rounded-md border border-border bg-background px-2 py-1.5"
            value={source}
            onChange={(event) => setSource(event.target.value)}
            data-testid="all-settings-source-filter"
          >
            <option value="">Any source</option>
            {SOURCES.map((value) => (
              <option key={value} value={value}>
                {SOURCE_WORDS[value]}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={unsetOnly}
            onChange={(event) => setUnsetOnly(event.target.checked)}
            data-testid="all-settings-unset-filter"
          />
          Only what is not set
        </label>
        <p className="text-sm text-muted-foreground" aria-live="polite">
          {visible.length} of {settings.length} settings
        </p>
      </div>
      {visible.map((setting) => {
        const where = home(setting.section);
        return (
          <div key={setting.key} className="grid gap-1">
            <SettingRow setting={setting} onSaved={settingSaved} />
            {where ? (
              <Link
                className="w-fit text-xs text-muted-foreground underline hover:text-foreground"
                to={`${where.to}#setting-${setting.key}`}
                data-testid={`all-settings-home-${setting.key}`}
              >
                Lives in {where.label}
              </Link>
            ) : null}
          </div>
        );
      })}
      <p className="text-sm text-muted-foreground">
        GitHub applications are configured in{" "}
        <Link
          className="underline hover:text-foreground"
          to="/admin/integrations"
        >
          Integrations
        </Link>
        , as whole applications rather than as individual keys.
      </p>
    </div>
  );
}
