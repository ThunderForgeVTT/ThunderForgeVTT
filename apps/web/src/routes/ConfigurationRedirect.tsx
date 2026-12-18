import { Navigate, useLocation } from "react-router-dom";

/** Spec 115: GitHub applications went to Integrations, the rest to Sign-in. */
export function ConfigurationRedirect() {
  const { hash } = useLocation();
  return hash === "#github-applications" ? (
    <Navigate to="/admin/integrations#github-applications" replace />
  ) : (
    <Navigate to="/admin/sign-in" replace />
  );
}
