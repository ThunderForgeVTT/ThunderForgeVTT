import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import type { ResolvedSetting } from "@/api/instanceSettings";
import { groupTitle, slugify } from "@/services/instanceSetup";
import {
  SettingRow,
  asRequiredSetting,
} from "../components/InstanceSettingsPanel";
import { settingSaved, useInstanceSettings } from "../useInstanceSettings";

/**
 * Spec 115 US3: the settings that live in one section, grouped by their
 * registry group, each with its value, source, history and lock (FR-005).
 */

/** The settings whose home is `section`, grouped, in declaration order. */
export function settingsBySection(
  settings: readonly ResolvedSetting[],
  section: string,
  except: readonly string[] = [],
): [string, ResolvedSetting[]][] {
  const groups = new Map<string, ResolvedSetting[]>();
  for (const setting of settings) {
    if (setting.section !== section || except.includes(setting.key)) continue;
    const bucket = groups.get(setting.group);
    if (bucket) bucket.push(setting);
    else groups.set(setting.group, [setting]);
  }
  return [...groups.entries()];
}

interface SectionSettingsProps {
  section: string;
  /** Keys drawn elsewhere in the section, such as a feature's switch. */
  except?: readonly string[];
}

export function SectionSettings({
  section,
  except = [],
}: SectionSettingsProps) {
  const { settings, error } = useInstanceSettings();
  if (error && !settings) {
    return <StatusBadge variant="danger">{error}</StatusBadge>;
  }
  if (!settings) {
    return <p className="text-muted-foreground">Reading this instance...</p>;
  }
  const groups = settingsBySection(settings, section, except);
  if (groups.length === 0) return null;
  return (
    <div className="grid gap-5" data-testid={`section-settings-${section}`}>
      {groups.map(([group, items]) => {
        const slug = slugify(group);
        const unset = items.filter(
          (setting) => !asRequiredSetting(setting).satisfied,
        ).length;
        return (
          <section
            key={group}
            id={`group-${slug}`}
            className="grid min-w-0 scroll-mt-32 gap-3"
            aria-labelledby={`settings-group-heading-${slug}`}
            data-testid={`settings-group-${group}`}
          >
            <div className="grid gap-1">
              <h3
                id={`settings-group-heading-${slug}`}
                className="text-lg font-semibold"
              >
                {groupTitle(group)}
              </h3>
              <p className="text-sm text-muted-foreground">
                {items.length} {items.length === 1 ? "setting" : "settings"}
                {unset > 0 ? ` · ${unset} not set yet` : " · all set"}.
              </p>
            </div>
            {items.map((setting) => (
              <SettingRow
                key={setting.key}
                setting={setting}
                onSaved={settingSaved}
              />
            ))}
          </section>
        );
      })}
    </div>
  );
}
