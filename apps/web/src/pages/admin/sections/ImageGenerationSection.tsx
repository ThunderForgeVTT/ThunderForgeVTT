import { Card } from "@thunderforge/ui/card/Card.tsx";
import { FEATURE_PICTURE_REFERENCES } from "@/api/featureFlags";
import { ImageGenerationPanel } from "../components/ImageGenerationPanel";
import { SettingRow } from "../components/InstanceSettingsPanel";
import { GuidedSetupLauncher } from "../guided/GuidedSetupLauncher";
import { settingSaved, useInstanceSettings } from "../useInstanceSettings";
import { SectionSettings } from "./SectionSettings";

/** Spec 129 (FR-052): reference pictures have a switch of their own. */
function PictureReferencesSwitch() {
  const { settings } = useInstanceSettings();
  const setting = settings?.find((s) => s.key === FEATURE_PICTURE_REFERENCES);
  if (!setting) return null;
  return (
    <section
      className="grid gap-3"
      aria-labelledby="picture-references-heading"
      data-testid="picture-references-switch"
    >
      <h3 id="picture-references-heading" className="text-lg font-semibold">
        Consistent pictures
      </h3>
      <SettingRow setting={setting} onSaved={settingSaved} />
    </section>
  );
}

export function ImageGenerationSection() {
  return (
    <div className="grid gap-4">
      <GuidedSetupLauncher id="image-generation" />
      <Card surface="parchment" className="grid gap-4 p-6">
        <PictureReferencesSwitch />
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
