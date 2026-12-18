import { useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import { DiskUsageChart } from "../components/DiskUsageChart";
import { GuidedSetupLauncher } from "../guided/GuidedSetupLauncher";
import { refreshDiskUsage } from "../useAdminPageData";
import { AdminData } from "./AdminData";
import { SectionSettings } from "./SectionSettings";

export function StorageSection() {
  const [refreshing, setRefreshing] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  const refresh = async () => {
    setRefreshing(true);
    setStatus(null);
    try {
      await refreshDiskUsage();
      setStatus("Disk usage recalculated from the current data root.");
    } catch (error) {
      setStatus(
        error instanceof Error
          ? error.message
          : "Failed to recalculate disk usage.",
      );
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <div className="grid gap-4">
      <GuidedSetupLauncher id="storage" />
      <Card surface="parchment" className="grid gap-4 p-6">
        <SectionSettings section="storage" />
      </Card>
      <AdminData>
        {(data) => (
          <Card surface="stone" className="grid gap-4 p-6">
            {status ? <StatusBadge variant="info">{status}</StatusBadge> : null}
            <DiskUsageChart
              usage={data.adminStats.diskUsage}
              onRefresh={refresh}
              isRefreshing={refreshing}
            />
          </Card>
        )}
      </AdminData>
    </div>
  );
}
