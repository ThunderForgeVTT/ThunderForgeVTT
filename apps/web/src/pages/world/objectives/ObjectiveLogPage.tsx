import { Link, useSearchParams } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { ObjectiveLogList } from "./ObjectiveLogList";

/**
 * Spec 106 US5: `/world/:id/objectives/log`. What happened to the world's
 * objectives, newest first. `?since=` narrows it to a date, so "since last
 * session" is a link.
 */
export default function ObjectiveLogPage() {
  const { world } = useWorldFrame();
  const [params, setParams] = useSearchParams();
  const since = params.get("since");
  const after = since ? new Date(since).toISOString() : null;

  return (
    <section className="grid min-w-0 gap-4" data-testid="objective-log-page">
      <SEO
        title={`${world.name} — Objective log`}
        description="What happened to this world's objectives."
        canonicalPath={`/world/${world.id}/objectives/log`}
        noindex
      />
      <Link
        to={`/world/${world.id}/objectives`}
        className="text-sm underline underline-offset-4"
      >
        All objectives
      </Link>
      <h2 className="text-2xl font-semibold">Log</h2>
      <label className="flex items-center gap-2 text-sm">
        Since
        <input
          type="date"
          className="h-9 rounded-md border border-input bg-background px-2"
          value={since ?? ""}
          onChange={(e) => {
            const next = new URLSearchParams(params);
            if (e.target.value) next.set("since", e.target.value);
            else next.delete("since");
            setParams(next, { replace: true });
          }}
          data-testid="objective-log-since"
        />
      </label>
      <ObjectiveLogList worldId={world.id} filter={{ after }} />
    </section>
  );
}
