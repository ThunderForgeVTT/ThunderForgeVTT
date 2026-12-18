import { Card } from "@thunderforge/ui/card/Card.tsx";
import { SectionSettings } from "./SectionSettings";

export function OtherSection() {
  return (
    <Card surface="parchment" className="grid gap-4 p-6">
      <SectionSettings section="other" />
    </Card>
  );
}
