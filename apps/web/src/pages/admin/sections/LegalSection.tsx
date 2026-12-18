import { Card } from "@thunderforge/ui/card/Card.tsx";
import { LegalEnquiriesPanel } from "../components/LegalEnquiriesPanel";
import { UndeliveredFeedbackPanel } from "../components/UndeliveredFeedbackPanel";
import { SectionSettings } from "./SectionSettings";

export function LegalSection() {
  return (
    <div className="grid gap-4">
      <Card surface="parchment" className="grid gap-4 p-6">
        <SectionSettings section="legal" />
      </Card>
      <Card
        id="enquiries"
        surface="parchment"
        className="grid scroll-mt-32 gap-4 p-6"
      >
        <p className="max-w-[70ch] text-muted-foreground">
          Terms disputes come from the terms of service page and privacy
          requests from the privacy policy page; both reach this screen without
          the sender needing an account. Work each one down and mark it closed.
        </p>
        <LegalEnquiriesPanel />
      </Card>
      {/* Spec 037 FR-021: the same job, things people sent this instance
          that an operator has to act on. */}
      <Card
        id="feedback"
        surface="stone"
        className="grid scroll-mt-32 gap-4 p-6"
      >
        <div className="grid gap-1">
          <h3 className="text-lg font-semibold">
            Feedback waiting to be sent on
          </h3>
          <p className="text-muted-foreground">
            Received and kept. Sending it on is separate and can fail.
          </p>
        </div>
        <UndeliveredFeedbackPanel />
      </Card>
    </div>
  );
}
