import { Card } from "@thunderforge/ui/card/Card.tsx";
import { TelemetryPanel } from "../TelemetryPanel";
import { SectionSettings } from "./SectionSettings";

/**
 * Spec 086 FR-035.4 and Constitution VII: the disclosure is here whether
 * telemetry is on or off, so this section is never hidden.
 */
export function TelemetrySection() {
  return (
    <Card
      id="telemetry-disclosure"
      surface="parchment"
      className="grid grid-cols-[minmax(0,1fr)] gap-4 p-6"
    >
      <TelemetryPanel />
      <SectionSettings section="telemetry" except={["telemetry.enabled"]} />
    </Card>
  );
}
