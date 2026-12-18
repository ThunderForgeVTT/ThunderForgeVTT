import { Card } from "@thunderforge/ui/card/Card.tsx";
import { ImageGenerationPanel } from "../components/ImageGenerationPanel";
import { GuidedSetupLauncher } from "../guided/GuidedSetupLauncher";
import { SectionSettings } from "./SectionSettings";

export function ImageGenerationSection() {
  return (
    <div className="grid gap-4">
      <GuidedSetupLauncher id="image-generation" />
      <Card surface="parchment" className="grid gap-4 p-6">
        <SectionSettings
          section="image-generation"
          except={["feature.image_generation"]}
        />
      </Card>
      {/* Spec 112: what people generated. */}
      <Card surface="stone" className="grid gap-4 p-6">
        <ImageGenerationPanel />
      </Card>
    </div>
  );
}
