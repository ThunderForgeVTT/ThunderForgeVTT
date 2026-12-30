import { spawn, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import type { Browser, Page } from "@playwright/test";
import {
  openAdminPage,
  readSetting,
  writeSetting,
  writeSettingOrThrow,
} from "./admin";
import { graphql } from "./helpers";

/**
 * Spec 112: the local AI suite in e2e. The worker is the real binary
 * (`cargo build -p thunderforge-local-ai`, a debug build), run with the
 * `mem` generator, which paints a flat picture instead of calling ComfyUI.
 */

export const FLAG = "feature.image_generation";

/** Spec 129: reference sheets and views, a second switch beside it. */
export const REFERENCES_FLAG = "feature.picture_references";

const REPO = resolve(__dirname, "../../../..");

export function workerBinary(): string {
  const dir = process.env.CARGO_TARGET_DIR ?? resolve(REPO, "target");
  return resolve(dir, "debug", "thunderforge-local-ai");
}

export function workerBuilt(): boolean {
  return existsSync(workerBinary());
}

/** Starts a `mem` worker for `key` against `server`. `negativePrompt`
 * (spec 116) is what it says its model does with "leave out" text; unset,
 * it says nothing, as a worker from before spec 116. `log` is a file it
 * writes every request to, one line of JSON each; `noReferences` (spec 129)
 * makes it one that cannot paint from reference pictures. */
export function startWorker(
  server: string,
  key: string,
  options: {
    negativePrompt?: "honoured" | "ignored";
    log?: string;
    noReferences?: boolean;
  } = {},
): ChildProcess {
  const child = spawn(workerBinary(), ["run"], {
    env: {
      ...process.env,
      IMAGEGEN_NEGATIVE_PROMPT: options.negativePrompt ?? "",
      THUNDERFORGE_URL: server,
      THUNDERFORGE_LOCAL_AI_KEY: key,
      IMAGEGEN_BACKEND: "mem",
      IMAGEGEN_MEM_DELAY_MS: "800",
      IMAGEGEN_MODEL_LABEL: "Test generator",
      ...(options.log ? { IMAGEGEN_MEM_LOG: options.log } : {}),
      ...(options.noReferences ? { IMAGEGEN_MEM_NO_REFERENCES: "true" } : {}),
      THUNDERFORGE_TEST_STACK: "1",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout?.resume();
  child.stderr?.resume();
  return child;
}

export async function stopWorker(child: ChildProcess | null): Promise<void> {
  if (!child || child.exitCode !== null) return;
  await new Promise<void>((done) => {
    child.once("exit", () => done());
    child.kill("SIGTERM");
    setTimeout(() => {
      child.kill("SIGKILL");
      done();
    }, 5_000);
  });
}

/** A worker key for the signed-in person, through GraphQL. */
export async function createKey(page: Page, name: string): Promise<string> {
  const result = await graphql<{
    data?: { createLocalAiKey: { secret: string } };
    errors?: { message: string }[];
  }>(
    page,
    `
      mutation ($name: String!) {
        createLocalAiKey(name: $name) {
          secret
        }
      }
    `,
    { name },
  );
  if (!result.data) {
    throw new Error(JSON.stringify(result.errors));
  }
  return result.data.createLocalAiKey.secret;
}

/** Switches the flag on for a spec, and back to what it was after. */
export async function flagOnForSpec(
  browser: Browser,
  flag: string = FLAG,
): Promise<{
  admin: Page;
  restore: () => Promise<void>;
  fixed: boolean;
}> {
  const admin = await openAdminPage(browser);
  const found = await readSetting(admin, flag);
  const original = found.source === "INSTANCE" ? found.value : null;
  const fixed = found.source === "ENVIRONMENT";
  if (!fixed) await writeSettingOrThrow(admin, flag, "true");
  return {
    admin,
    fixed,
    restore: async () => {
      if (!fixed) await writeSetting(admin, flag, original);
      await admin.context().close();
    },
  };
}
