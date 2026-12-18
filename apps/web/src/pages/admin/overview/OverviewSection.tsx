import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import {
  fetchAdminAttention,
  fetchAdminHealth,
  type AttentionItem,
  type HealthPart,
} from "@/api/adminOverview";
import type { AdminSettingsData } from "@/types/admin";
import { ADMIN_SECTIONS } from "../components/adminSections";
import { AfterSetupCard } from "../components/AfterSetupCard";
import { MetricsCard } from "../components/MetricsCard";
import { ReadinessPanel } from "../components/ReadinessPanel";
import { AdminData } from "../sections/AdminData";
import { GUIDED_SETUPS, guidedSetupHref } from "../guided/guidedSetups";

/**
 * Spec 115 US1: the overview, in the owner's order: what needs you, whether
 * the parts are well, then usage (owner answer 3). Each reads on its own, so
 * a slow health check never holds the list above it (FR-008). State is said
 * in words beside its colour, never by colour alone.
 */

function useLoad<T>(load: () => Promise<T>) {
  const [value, setValue] = useState<T | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    load()
      .then((next) => active && setValue(next))
      .catch(() => active && setFailed(true));
    return () => {
      active = false;
    };
  }, [load]);
  return { value, failed };
}

function sectionHref(item: AttentionItem): string {
  const to =
    ADMIN_SECTIONS.find((section) => section.id === item.section)?.to ??
    "/admin/all-settings";
  return item.anchor ? `${to}#${anchorId(item)}` : to;
}

/** FR-018: a gap with a guided setup links straight into it. */
function guidedFor(item: AttentionItem): string | null {
  if (item.kind !== "CAPABILITY_GAP") return null;
  const setup = Object.values(GUIDED_SETUPS).find(
    (definition) => definition.section === item.section,
  );
  return setup ? guidedSetupHref(setup.id) : null;
}

function anchorId(item: AttentionItem): string {
  return item.kind === "CAPABILITY_GAP"
    ? `setting-${item.anchor}`
    : `${item.anchor}`;
}

function deadline(iso: string): string {
  return new Date(iso).toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export function AttentionList() {
  const { value, failed } = useLoad(fetchAdminAttention);
  if (failed) {
    return (
      <StatusBadge variant="danger">
        What needs attention could not be read.
      </StatusBadge>
    );
  }
  if (!value) return <Loader label="Checking what needs attention" />;
  if (value.length === 0) {
    return (
      <p data-testid="attention-empty" className="text-muted-foreground">
        Everything is in order.
      </p>
    );
  }
  return (
    <ul className="grid gap-2" data-testid="attention-list">
      {value.map((item) => (
        <li
          key={`${item.kind}-${item.anchor ?? item.section}`}
          className="flex flex-wrap items-baseline justify-between gap-2 rounded-lg border border-border p-3"
          data-testid={`attention-${item.kind}`}
        >
          <span>
            {item.sentence}
            {item.earliestDeadline ? (
              <strong className="ml-1">
                (by {deadline(item.earliestDeadline)})
              </strong>
            ) : null}
          </span>
          <span className="flex flex-wrap gap-3">
            {guidedFor(item) ? (
              <Link
                className="text-sm underline"
                to={guidedFor(item) ?? ""}
                data-testid={`attention-guided-${item.section}`}
              >
                Set it up step by step
              </Link>
            ) : null}
            <Link className="text-sm underline" to={sectionHref(item)}>
              Open
            </Link>
          </span>
        </li>
      ))}
    </ul>
  );
}

const HEALTH_WORDS: Record<string, string> = {
  OK: "Working",
  FAILING: "Failing",
  OFF: "Off",
  TIMED_OUT: "Not answering",
};

const PART_NAMES: Record<string, string> = {
  DATABASE: "Database",
  STORAGE: "File storage",
  MAIL: "Mail",
  TELEMETRY: "Telemetry",
};

function variantOf(state: string) {
  if (state === "OK") return "success" as const;
  if (state === "OFF") return "info" as const;
  return "danger" as const;
}

export function HealthList() {
  const { value, failed } = useLoad(fetchAdminHealth);
  if (failed) {
    return (
      <StatusBadge variant="danger">Health could not be read.</StatusBadge>
    );
  }
  if (!value) return <Loader label="Checking health" />;
  return (
    <ul className="grid gap-2 sm:grid-cols-2" data-testid="health-list">
      {value.map((part: HealthPart) => (
        <li
          key={part.part}
          className="grid gap-1 rounded-lg border border-border p-3"
          data-testid={`health-${part.part}`}
          data-state={part.state}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium">
              {PART_NAMES[part.part] ?? part.part}
            </span>
            <StatusBadge variant={variantOf(part.state)}>
              {HEALTH_WORDS[part.state] ?? part.state}
            </StatusBadge>
          </div>
          <p className="text-sm text-muted-foreground">{part.sentence}</p>
        </li>
      ))}
    </ul>
  );
}

export function OverviewSection() {
  return (
    <div className="grid gap-4" data-testid="admin-overview">
      <AfterSetupCard />
      <Card surface="parchment" className="grid gap-3 p-5">
        <h3 className="text-lg font-semibold">Needs attention</h3>
        <AttentionList />
      </Card>
      <Card surface="stone" className="grid gap-3 p-5">
        <h3 className="text-lg font-semibold">Health</h3>
        <HealthList />
        <section
          id="readiness"
          className="grid scroll-mt-32 gap-2"
          aria-labelledby="overview-readiness"
        >
          <h4 id="overview-readiness" className="font-semibold">
            What this instance can do
          </h4>
          <ReadinessPanel />
        </section>
      </Card>
      <section className="grid gap-3" aria-labelledby="overview-usage">
        <h3 id="overview-usage" className="text-lg font-semibold">
          Usage
        </h3>
        <AdminData>
          {(data) => (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-3">
              {metricItems(data).map((item) => (
                <MetricsCard key={item.title} {...item} />
              ))}
            </div>
          )}
        </AdminData>
      </section>
    </div>
  );
}

function metricItems(data: AdminSettingsData) {
  return [
    {
      title: "Users",
      value: data.adminStats.totalUsers.toLocaleString(),
      subtitle: "Total accounts recorded in persisted auth state.",
      icon: "actors" as const,
      emphasis: "gold" as const,
    },
    {
      title: "Worlds",
      value: data.adminStats.totalWorlds.toLocaleString(),
      subtitle: "Durable worlds currently tracked in PostgreSQL.",
      icon: "worlds" as const,
      emphasis: "violet" as const,
    },
    {
      title: "Tokens",
      value: data.adminStats.totalWorldTokens.toLocaleString(),
      subtitle: "Every token row in the database, across all worlds.",
      icon: "tokens" as const,
      emphasis: "forest" as const,
    },
    {
      title: "Events",
      value: data.adminStats.totalWorldEvents.toLocaleString(),
      subtitle: "Every world event ever recorded, not a live rate.",
      icon: "spark" as const,
      emphasis: "gold" as const,
    },
    {
      title: "Policies",
      value: data.adminStats.totalPolicies.toLocaleString(),
      subtitle: "Permission rules currently stored in policy tables.",
      icon: "shield" as const,
      emphasis: "violet" as const,
    },
    {
      title: "Storage",
      value: `${(data.adminStats.diskUsageBytes / (1024 * 1024)).toFixed(1)} MB`,
      subtitle: "Approximate footprint under the configured data root.",
      icon: "inventory" as const,
      emphasis: "forest" as const,
    },
  ];
}
