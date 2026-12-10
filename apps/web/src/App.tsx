import { lazy, Suspense, useEffect } from "react";
import { useLocation } from "react-router-dom";
import { AppErrorBoundary } from "@/components/AppErrorBoundary";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { Toaster } from "@thunderforge/ui/sonner.tsx";
import { useSetupStatus } from "./hooks/useSetupStatus";
import AppRoutes from "./routes/AppRoutes";
import { pageLoaders, schedulePagePrefetch } from "./routes/pageLoaders";

const StatusPage = lazy(pageLoaders.status);

export default function App() {
  const location = useLocation();
  const { setupStatus, isLoading, error, refreshSetupStatus } =
    useSetupStatus();

  useEffect(() => {
    if (!setupStatus) {
      return;
    }

    schedulePagePrefetch(
      setupStatus.setup_required
        ? ["setup", "setupCallback"]
        : ["login", "signup"],
    );
  }, [setupStatus]);

  // The status page must work even when the setup/GraphQL service is
  // unreachable — that's precisely the situation it exists to diagnose —
  // so it's rendered ahead of any setupStatus loading/error gate below.
  if (location.pathname === "/status") {
    return (
      <Suspense fallback={<Loader fullScreen label="Loading system status" />}>
        <StatusPage />
      </Suspense>
    );
  }

  if (isLoading || !setupStatus) {
    if (isLoading) {
      return <Loader fullScreen label="Checking instance setup" />;
    }

    return (
      <main>
        <SEO
          title="Connection issue | ThunderForge VTT"
          description="ThunderForge could not reach the setup service."
          noindex
        />
        <Container>
          <Card
            style={{ marginBlock: "6rem" }}
            className="grid gap-3 p-6 text-center"
          >
            <h1 className="text-2xl font-semibold">
              ThunderForge could not load the current instance state.
            </h1>
            <p className="text-muted-foreground">
              {error ??
                "The setup service did not respond. Confirm the server is running and try again."}
            </p>
            <div className="flex flex-wrap justify-center gap-3">
              <Button onClick={() => void refreshSetupStatus()}>Retry</Button>
              <Button variant="secondary" asChild>
                <a href="/status">View system status</a>
              </Button>
            </div>
          </Card>
        </Container>
      </main>
    );
  }

  return (
    <>
      <SEO
        title="ThunderForge VTT"
        description="Persistent worlds, secure first-run setup, and collaborative tabletop play in a fast React and Bevy experience."
        keywords={["virtual tabletop", "React Vite", "Bevy", "ThunderForge"]}
        prefetchHrefs={
          setupStatus.setup_required ? ["/setup"] : ["/login", "/signup"]
        }
      />
      <AppErrorBoundary>
        <AppRoutes
          setupStatus={setupStatus}
          onSetupStatusRefresh={refreshSetupStatus}
        />
      </AppErrorBoundary>
      {/*
        Where every `toast(...)` in the application renders.

        It had no mount at all until spec 045 needed one, which meant the
        notices already being raised — `MissingPackNotice`, telling a
        participant their world's pack is missing — went nowhere. Sonner
        without a Toaster does not warn; it simply does not appear.
      */}
      <Toaster />
    </>
  );
}
