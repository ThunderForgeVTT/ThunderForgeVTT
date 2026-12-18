import { useEffect, useState } from "react";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { StatusBadge } from "@thunderforge/ui/status-badge/StatusBadge.tsx";
import {
  getInstanceAccessSettings,
  type InstanceAccessSettings,
} from "@/api/instanceAccess";
import type { AdminBootstrapSettings } from "@/types/admin";
import { AccessPanel } from "../components/AccessPanel";
import { OAuthProvidersTable } from "../components/OAuthProvidersTable";
import { SecurityPanel } from "../components/SecurityPanel";
import { saveOAuthProvider, saveTwoFactorPolicy } from "../useAdminPageData";
import { ProviderSetupLauncher } from "../guided/GuidedSetupLauncher";
import { AdminData } from "./AdminData";
import { SectionSettings } from "./SectionSettings";

/**
 * Who may create an account, who people sign in with, and who has to prove
 * who they are. Its panels are imported here, not each lazily: a panel
 * arriving late would suspend the whole section and hide what an operator
 * was typing into the one beside it.
 */
export function SignInSection() {
  return (
    <div className="grid gap-4">
      <Card surface="parchment" className="grid gap-4 p-6">
        <h3 className="text-lg font-semibold">Who may create an account</h3>
        <AccessSection />
        <SectionSettings section="sign-in" />
      </Card>
      <Card surface="parchment" className="grid gap-4 p-6">
        <div className="grid gap-1">
          <h3 className="text-lg font-semibold">OAuth providers</h3>
          <p className="text-muted-foreground">
            Who people can sign in with, what each provider holds, and whether
            its button is on the sign-in page. Open a row to change one.
          </p>
        </div>
        <ProviderSetupLauncher />
        <AdminData>
          {(data) => (
            <OAuthProvidersTable
              providers={data.oauthProviders}
              onSave={saveOAuthProvider}
            />
          )}
        </AdminData>
      </Card>
      <AdminData>
        {(data) => (
          <Card surface="stone" className="grid gap-4 p-6">
            <SecurityPanel
              settings={data.authSecuritySettings}
              bootstrapSettings={
                data.adminBootstrapSettings as AdminBootstrapSettings | null
              }
              coverage={data.twoFactorCoverage}
              onUpdate={saveTwoFactorPolicy}
            />
          </Card>
        )}
      </AdminData>
    </div>
  );
}

/** Spec 035: read when the section is reached, not with the page. */
function AccessSection() {
  const [settings, setSettings] = useState<InstanceAccessSettings | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    void getInstanceAccessSettings()
      .then((value) => {
        if (active) setSettings(value);
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, []);
  if (settings) {
    return <AccessPanel settings={settings} onPolicyChange={setSettings} />;
  }
  return failed ? (
    <StatusBadge variant="danger">Access settings did not load.</StatusBadge>
  ) : (
    <Loader label="Loading access settings" />
  );
}
