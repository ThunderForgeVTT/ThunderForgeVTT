import { StrictMode, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { TooltipProvider } from "../src/tooltip.tsx";
import type { Covered, FixtureInput, Fixtures } from "../src/fixtures.ts";
import "./harness.css";

/**
 * Spec 104 T036: one fixture, alone, at
 * `?component=<file>#<export>&input=ordinary|stress|empty&theme=light|dark`.
 * `<file>` is the module's path under `src/` (`button/Button.tsx`). With
 * `?list` it prints every fixture key instead, for a person looking.
 */
const modules = import.meta.glob<{ fixtures: Fixtures; covered?: Covered }>(
  "../src/**/*.fixtures.tsx",
  { eager: true },
);

function registry(): Map<string, Fixtures[string]> {
  const all = new Map<string, Fixtures[string]>();
  for (const [file, mod] of Object.entries(modules)) {
    const module = file
      .replace("../src/", "")
      .replace(/\.fixtures\.tsx$/, ".tsx");
    for (const [name, fixture] of Object.entries(mod.fixtures)) {
      all.set(`${module}#${name}`, fixture);
    }
  }
  return all;
}

function Frame({ width, children }: { width?: number; children: ReactNode }) {
  return (
    <main className="p-4">
      <div data-fixture style={width ? { width, maxWidth: "100%" } : undefined}>
        {children}
      </div>
    </main>
  );
}

function App() {
  const params = new URLSearchParams(window.location.search);
  const all = registry();
  if (params.has("list")) {
    return (
      <Frame>
        <ul data-fixture-list>
          {[...all.keys()].sort().map((key) => (
            <li key={key}>{key}</li>
          ))}
        </ul>
      </Frame>
    );
  }
  const key = params.get("component") ?? "";
  const input = (params.get("input") ?? "ordinary") as FixtureInput;
  const fixture = all.get(key);
  const render = fixture?.[input];
  if (!fixture || !render) {
    return (
      <p data-fixture-missing>
        No {input} fixture for {key || "(no component)"}.
      </p>
    );
  }
  return (
    <MemoryRouter>
      <TooltipProvider>
        <Frame width={fixture.container}>{render()}</Frame>
      </TooltipProvider>
    </MemoryRouter>
  );
}

const theme = new URLSearchParams(window.location.search).get("theme");
document.documentElement.classList.toggle("dark", theme === "dark");
document.documentElement.style.colorScheme =
  theme === "dark" ? "dark" : "light";

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
