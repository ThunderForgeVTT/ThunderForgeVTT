import { Card } from "@thunderforge/ui/card/Card.tsx";
import { InstanceSettingsPanel } from "../components/InstanceSettingsPanel";

export function AllSettingsSection() {
  return (
    <Card surface="parchment" className="grid gap-4 p-6">
      <InstanceSettingsPanel />
    </Card>
  );
}
