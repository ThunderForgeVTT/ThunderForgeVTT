import { Card } from "@thunderforge/ui/card/Card.tsx";
import { MailPanel } from "../components/MailPanel";
import { GuidedSetupLauncher } from "../guided/GuidedSetupLauncher";

export function MailSection() {
  return (
    <div className="grid gap-4">
      <GuidedSetupLauncher id="mail" />
      <Card surface="stone" className="grid gap-4 p-6">
        <MailPanel />
      </Card>
    </div>
  );
}
