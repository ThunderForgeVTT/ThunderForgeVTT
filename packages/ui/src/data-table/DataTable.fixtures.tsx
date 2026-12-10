import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { StatusBadge } from "../status-badge/StatusBadge.tsx";
import { DataDetailRow, DataTable } from "./DataTable.tsx";

// As the admin page's OAuth providers table draws it.
const COLUMNS = [
  "Provider",
  "Credentials",
  "Source",
  "Sign-in",
  "Actions",
] as const;
const COLUMN_WIDTHS = ["28%", "18%", "26%", "16%", "12%"] as const;

interface Provider {
  id: string;
  name: string;
  configured: boolean;
  enabled: boolean;
  source: string;
}

const PROVIDERS: Provider[] = [
  {
    id: "github",
    name: "GitHub",
    configured: true,
    enabled: true,
    source: "Secret stored here",
  },
  {
    id: "discord",
    name: "Discord",
    configured: true,
    enabled: false,
    source: "From the environment",
  },
  {
    id: "google",
    name: "Google",
    configured: false,
    enabled: false,
    source: "No secret yet",
  },
];

function ProviderRow({
  provider,
  open,
}: {
  provider: Provider;
  open?: boolean;
}) {
  return (
    <tr className="border-b border-border last:border-b-0">
      <th scope="row" className="px-3 py-3 text-left font-semibold">
        <span className="block">{provider.name}</span>
        <span className="block text-xs font-normal text-muted-foreground">
          {provider.id}
        </span>
      </th>
      <td className="px-3 py-3">
        <StatusBadge variant={provider.configured ? "success" : "info"}>
          {provider.configured ? "Configured" : "Awaiting credentials"}
        </StatusBadge>
      </td>
      <td className="px-3 py-3 text-muted-foreground">{provider.source}</td>
      <td className="px-3 py-3">
        <StatusBadge variant={provider.enabled ? "success" : "warning"}>
          {provider.enabled ? "Enabled" : "Disabled"}
        </StatusBadge>
      </td>
      <td className="px-3 py-3">
        <Button
          type="button"
          variant={provider.configured ? "ghost" : "secondary"}
          size="sm"
          aria-expanded={open ?? false}
        >
          {open ? "Done" : provider.configured ? "Edit" : "Configure"}
        </Button>
      </td>
    </tr>
  );
}

const stressProviders: Provider[] = Array.from({ length: 60 }, (_, i) => ({
  id: i % 4 === 0 ? LONG_TOKEN.slice(0, 120) : `provider-${i}`,
  name: stressName(`provider-${i}`),
  configured: i % 2 === 0,
  enabled: i % 3 === 0,
  source: i % 5 === 0 ? stressName(`source-${i}`) : "Secret stored here",
}));

export const fixtures: Fixtures = {
  DataTable: {
    ordinary: () => (
      <DataTable
        label="OAuth providers"
        columns={COLUMNS}
        columnWidths={COLUMN_WIDTHS}
      >
        <tbody>
          {PROVIDERS.map((provider, i) => [
            <ProviderRow
              key={provider.id}
              provider={provider}
              open={i === 0}
            />,
            i === 0 ? (
              <DataDetailRow
                key={`${provider.id}-editor`}
                columnCount={COLUMNS.length}
              >
                <p className="text-sm">
                  Client id and secret for {provider.name} go here.
                </p>
              </DataDetailRow>
            ) : null,
          ])}
        </tbody>
      </DataTable>
    ),
    // Sixty rows of long names and ids, one with its editor open, in a box
    // a phone is wide: the table scrolls inside its region, not the page.
    stress: () => (
      <DataTable
        label="OAuth providers"
        columns={COLUMNS}
        columnWidths={COLUMN_WIDTHS}
      >
        <tbody>
          {stressProviders.map((provider, i) => [
            <ProviderRow
              key={provider.id + i}
              provider={provider}
              open={i === 1}
            />,
            i === 1 ? (
              <DataDetailRow key={`editor-${i}`} columnCount={COLUMNS.length}>
                <p className="text-sm">{LONG_TOKEN}</p>
              </DataDetailRow>
            ) : null,
          ])}
        </tbody>
      </DataTable>
    ),
    empty: () => (
      <DataTable
        label="Your worlds"
        columns={["World", "Game system", "Your role", "Players", "Play"]}
      >
        <tbody />
      </DataTable>
    ),
    container: 320,
  },
};

export const covered: Covered = {
  DataDetailRow: "inside the DataTable fixture (an open row's editor)",
};
