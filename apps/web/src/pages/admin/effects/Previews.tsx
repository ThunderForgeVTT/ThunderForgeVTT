import { Button } from "@thunderforge/ui/button/Button.tsx";
import { LegalProse } from "@/components/legal/LegalProse";

/**
 * Spec 115 FR-025: what people will see, drawn from the value being typed
 * before it is saved. Legal prose goes through the renderer the legal pages
 * use, so the operator's placeholders resolve here as they will there, and a
 * sign-in button is the button the sign-in page draws.
 */

const LEGAL_PROSE = /^legal\./;

/** Whether `settingKey` has a preview. */
export function hasPreview(settingKey: string): boolean {
  return (
    settingKey === "realm_name" ||
    settingKey === "welcome_message" ||
    LEGAL_PROSE.test(settingKey)
  );
}

function Frame({
  settingKey,
  children,
}: {
  settingKey: string;
  children: React.ReactNode;
}) {
  return (
    <figure
      className="grid min-w-0 gap-2 rounded-lg border border-dashed border-border p-3"
      data-testid={`setting-preview-${settingKey}`}
    >
      <figcaption className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
        Preview
      </figcaption>
      {children}
    </figure>
  );
}

export function SettingPreview({
  settingKey,
  value,
}: {
  settingKey: string;
  value: string;
}) {
  if (!hasPreview(settingKey) || value.trim() === "") return null;
  if (settingKey === "realm_name") {
    return (
      <Frame settingKey={settingKey}>
        <p className="text-lg font-semibold [overflow-wrap:anywhere]">
          {value}
        </p>
      </Frame>
    );
  }
  if (settingKey === "welcome_message") {
    return (
      <Frame settingKey={settingKey}>
        <p className="[overflow-wrap:anywhere]">{value}</p>
      </Frame>
    );
  }
  return (
    <Frame settingKey={settingKey}>
      <LegalProse body={value} />
    </Frame>
  );
}

/** A provider's button as the sign-in page draws it. */
export function SignInButtonPreview({ name }: { name: string }) {
  if (name.trim() === "") return null;
  return (
    <Frame settingKey="sign-in-button">
      <div>
        <Button
          type="button"
          variant="secondary"
          className="pointer-events-none h-auto min-h-8 max-w-full whitespace-normal py-1.5 text-left"
          icon="wand"
          tabIndex={-1}
          aria-hidden="true"
        >
          Continue with {name}
        </Button>
      </div>
    </Frame>
  );
}
