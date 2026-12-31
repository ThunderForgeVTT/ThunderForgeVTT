import type { ReactNode } from "react";
import { SEO } from "@/components/seo/SEO";
import {
  useWorldFrame,
  useWorldPageArea,
} from "@/layouts/world-frame/WorldFrameContext";
import type { WorldAreaId } from "@/layouts/world-frame/worldAreas";

/**
 * Spec 105 US6 (FR-026): the frame of one compendium kind's own page, the
 * way the lore has one. The list inside is the compendium section that used
 * to live on the home, whole: its search, its filters, and "Add" for those
 * who may. Its heading and words are the navigation's, so a player reads
 * "People you've met" here as there.
 */
export function CompendiumDestination({
  area,
  path,
  actions,
  children,
}: {
  area: WorldAreaId;
  path: string;
  /** Beside the heading: what a Game Master makes here. */
  actions?: ReactNode;
  children: ReactNode;
}) {
  const { world, areas } = useWorldFrame();
  useWorldPageArea(area);
  const meta = areas.find((candidate) => candidate.id === area);
  const label = meta?.title ?? meta?.label ?? area;
  return (
    <div className="grid min-w-0 gap-6" data-testid={`${area}-destination`}>
      <SEO
        title={`${world.name} — ${label}`}
        description={meta?.description ?? label}
        canonicalPath={`/world/${world.id}/${path}`}
        noindex
      />
      <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-3">
        <div className="grid gap-1">
          <h2 className="text-2xl font-semibold">{label}</h2>
          {meta?.description ? (
            <p className="max-w-[70ch] text-sm text-muted-foreground">
              {meta.description}
            </p>
          ) : null}
        </div>
        {actions}
      </header>
      {children}
    </div>
  );
}
