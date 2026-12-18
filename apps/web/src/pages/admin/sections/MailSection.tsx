import { Card } from "@thunderforge/ui/card/Card.tsx";
import { MailPanel } from "../components/MailPanel";

export function MailSection() {
  return (
    <Card surface="stone" className="grid gap-4 p-6">
      <MailPanel />
    </Card>
  );
}
