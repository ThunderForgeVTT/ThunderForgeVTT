import { Card } from "@thunderforge/ui/card/Card.tsx";
import { AssistantsUsagePanel } from "../components/AssistantsUsagePanel";

export function AssistantsSection() {
  return (
    <Card surface="stone" className="grid gap-4 p-6">
      {/* Spec 107 T083 (SC-010): assistants' writing, per account. */}
      <AssistantsUsagePanel />
    </Card>
  );
}
