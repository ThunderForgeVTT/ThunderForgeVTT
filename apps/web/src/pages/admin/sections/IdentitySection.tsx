import { Card } from "@thunderforge/ui/card/Card.tsx";
import { SectionSettings } from "./SectionSettings";

export function IdentitySection() {
  return (
    <Card surface="parchment" className="grid gap-4 p-6">
      <SectionSettings section="identity" />
    </Card>
  );
}
