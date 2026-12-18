import { Navigate, useLocation, useSearchParams } from "react-router-dom";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { slugify } from "@/services/instanceSetup";
import { ADMIN_SECTIONS } from "./components/adminSections";
import { useInstanceSettings } from "./useInstanceSettings";

/**
 * Spec 115 (contracts/admin-routes.md): `/admin/instance?group=<slug>` was the
 * one page of every setting. A link to a group lands on the section that
 * group now lives in, at the group; with no group, on All settings. Which
 * section that is comes from the server (`ResolvedSetting.section`), so this
 * keeps no map of its own.
 */
export default function InstanceGroupRedirect() {
  const [params] = useSearchParams();
  const { hash } = useLocation();
  const group = params.get("group");
  const { settings, error } = useInstanceSettings();

  if (!group) return <Navigate to={`/admin/all-settings${hash}`} replace />;
  if (!settings && !error) return <Loader label="Finding that setting" />;

  const home = settings?.find((s) => slugify(s.group) === group)?.section;
  const to = ADMIN_SECTIONS.find((s) => s.id === home)?.to;
  if (!to) return <Navigate to="/admin/all-settings" replace />;
  return <Navigate to={`${to}${hash || `#group-${group}`}`} replace />;
}
