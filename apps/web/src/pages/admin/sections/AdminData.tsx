import type { ReactNode } from "react";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import type { AdminSettingsData } from "@/types/admin";
import { useAdminPageData } from "../useAdminPageData";

/**
 * The part of a section that waits for the page's shared admin query. Only
 * this part waits; the rest of its section is already there.
 */
export function AdminData({
  children,
}: {
  children: (data: AdminSettingsData) => ReactNode;
}) {
  const { data, error } = useAdminPageData();
  if (data) return <>{children(data)}</>;
  return error ? (
    <StatusBadge variant="danger">{error}</StatusBadge>
  ) : (
    <Loader label="Loading admin settings" />
  );
}
