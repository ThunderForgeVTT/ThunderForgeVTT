import { Suspense, useEffect, useRef, type ReactNode } from "react";
import { useSearchParams } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { lazyNamed } from "@thunderforge/ui/section-stream/lazyNamed.ts";
import { GUIDED_SETUPS } from "./guidedSetups";

const GuidedSetup = lazyNamed(() => import("./GuidedSetup"), "GuidedSetup");
const ProviderSetup = lazyNamed(
  () => import("./ProviderSetup"),
  "ProviderSetup",
);

/**
 * The way into a guided setup from its section (FR-018). `?guided=<id>` opens
 * it, which is how the overview's "needs attention" item and a feature
 * switched on for the first time link to it; closing it takes the parameter
 * away again.
 */
function LauncherShell({
  id,
  invitation,
  children,
}: {
  id: string;
  invitation: string;
  children: (close: () => void) => ReactNode;
}) {
  const [params, setParams] = useSearchParams();
  const open = params.get("guided") === id;
  const anchor = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) anchor.current?.scrollIntoView({ block: "start" });
  }, [open]);

  const setOpen = (next: boolean) =>
    setParams(
      (current) => {
        const copy = new URLSearchParams(current);
        if (next) copy.set("guided", id);
        else copy.delete("guided");
        return copy;
      },
      { replace: true, preventScrollReset: true },
    );

  return (
    <div ref={anchor} className="grid scroll-mt-32 gap-3">
      {open ? (
        // Its own boundary: the setup arriving never hides the section.
        <Suspense fallback={<Loader label="Loading the guided setup" />}>
          {children(() => setOpen(false))}
        </Suspense>
      ) : (
        <div className="flex flex-wrap items-center gap-3 rounded-lg border border-dashed border-border p-3">
          <p className="min-w-0 flex-1 text-sm text-muted-foreground">
            {invitation}
          </p>
          <Button
            size="sm"
            variant="secondary"
            icon="wand"
            onClick={() => setOpen(true)}
            data-testid={`guided-open-${id}`}
          >
            Set up step by step
          </Button>
        </div>
      )}
    </div>
  );
}

export function GuidedSetupLauncher({ id }: { id: string }) {
  const definition = GUIDED_SETUPS[id];
  if (!definition) return null;
  return (
    <LauncherShell
      id={id}
      invitation="New to this? Answer a few questions, test them, then apply them all at once."
    >
      {(close) => <GuidedSetup definition={definition} onClose={close} />}
    </LauncherShell>
  );
}

/** The same, for a sign-in provider (T040). */
export function ProviderSetupLauncher() {
  return (
    <LauncherShell
      id="provider"
      invitation="Adding a sign-in provider? Go through it one question at a time, test it, then apply it."
    >
      {(close) => <ProviderSetup onClose={close} />}
    </LauncherShell>
  );
}
