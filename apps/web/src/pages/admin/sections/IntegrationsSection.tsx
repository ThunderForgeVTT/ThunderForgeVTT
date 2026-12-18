import { Card } from "@thunderforge/ui/card/Card.tsx";
import { GitHubAppsPanel } from "../components/GitHubAppsPanel";
import { ManifestEditor } from "../components/ManifestEditor";
import { saveManifestKey } from "../useAdminPageData";
import { AdminData } from "./AdminData";

export function IntegrationsSection() {
  return (
    <div className="grid gap-4">
      {/* Spec 040 US5 / ADR-090: reads its own data. */}
      <Card
        id="github-applications"
        surface="parchment"
        className="grid scroll-mt-32 gap-4 p-6"
      >
        <div className="grid gap-1">
          <h3 className="text-lg font-semibold">GitHub applications</h3>
          <p className="text-muted-foreground">
            Which application each subsystem acts as, and where each value came
            from.
          </p>
        </div>
        <GitHubAppsPanel />
      </Card>
      <Card surface="parchment" className="grid gap-4 p-6">
        <div className="grid gap-1">
          <h3 className="text-lg font-semibold">System manifest</h3>
          <p className="text-muted-foreground">
            Every key in the manifest file, and which of them this screen may
            change.
          </p>
        </div>
        <AdminData>
          {(data) => (
            <ManifestEditor
              manifest={data.systemManifest}
              onSaveKey={saveManifestKey}
            />
          )}
        </AdminData>
      </Card>
    </div>
  );
}
