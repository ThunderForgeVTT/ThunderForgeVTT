import { describe, expect, it } from "vitest";
import { GraphQLRequestError } from "@/api/graphqlClient";
import type {
  ImageGenerationJob,
  ImageGenerationState,
} from "@/api/imageGeneration";
import { followJob, inMaking, isFinal, refusalOf } from "./useImageGeneration";

function job(state: ImageGenerationState, stage: string | null = null) {
  return {
    id: "job-1",
    worldId: "world-1",
    target: { kind: "ACTOR", id: "actor-1", role: "portrait" },
    state,
    stage,
    reasonCode: null,
    reasonMessage: null,
    shape: "PORTRAIT",
    width: 832,
    height: 1216,
    createdAt: "2026-12-17T10:00:00Z",
    finishedAt: null,
    candidateUrl: null,
    candidateExpiresAt: null,
    asset: null,
    generation: {
      prompt: "a knight",
      negativePrompt: "",
      negativePromptUsed: null,
      workerName: null,
      modelLabel: null,
      seed: null,
      width: 832,
      height: 1216,
      requestedByName: "Mira",
      assistantClient: null,
      createdAt: "2026-12-17T10:00:00Z",
    },
    notice: null,
  } as ImageGenerationJob;
}

describe("a job's states", () => {
  it("is in the making while waiting or running, and nowhere else", () => {
    expect(inMaking(job("WAITING"))).toBe(true);
    expect(inMaking(job("RUNNING"))).toBe(true);
    expect(inMaking(job("FINISHED"))).toBe(false);
    expect(inMaking(null)).toBe(false);
  });

  it("is final once used, thrown away or ended, but not while it waits to be used", () => {
    expect(isFinal(job("FINISHED"))).toBe(false);
    for (const state of [
      "ACCEPTED",
      "DISCARDED",
      "EXPIRED",
      "FAILED",
      "TIMED_OUT",
      "CANCELLED",
      "INTERRUPTED",
    ] as const) {
      expect(isFinal(job(state)), state).toBe(true);
    }
  });
});

describe("following a job", () => {
  it("reports each change and stops when the picture is ready", async () => {
    const answers = [
      job("RUNNING", "sampling"),
      job("RUNNING", "uploading"),
      job("FINISHED"),
    ];
    const seen: string[] = [];
    const last = await followJob(
      job("WAITING"),
      async () => answers.shift()!,
      () => true,
      (j) => seen.push(`${j.state}:${j.stage ?? ""}`),
    );
    expect(seen).toEqual([
      "RUNNING:sampling",
      "RUNNING:uploading",
      "FINISHED:",
    ]);
    expect(last.state).toBe("FINISHED");
  });

  it("looks again after a dropped request", async () => {
    let calls = 0;
    const last = await followJob(
      job("WAITING"),
      async () => {
        calls += 1;
        if (calls === 1) throw new Error("network");
        return job("FAILED");
      },
      () => true,
      () => {},
      0,
    );
    expect(calls).toBe(2);
    expect(last.state).toBe("FAILED");
  });

  it("stops at once when the caller stops watching, and reports nothing more", async () => {
    let watching = true;
    const seen: string[] = [];
    await followJob(
      job("WAITING"),
      async () => {
        watching = false;
        return job("RUNNING");
      },
      () => watching,
      (j) => seen.push(j.state),
    );
    expect(seen).toEqual([]);
  });
});

describe("a refusal", () => {
  it("keeps the server's code, words and when to try again", () => {
    const refusal = refusalOf(
      new GraphQLRequestError("refused", {
        errors: ["Your image generator is busy."],
        codes: ["GENERATOR_BUSY"],
        extensions: [{ code: "GENERATOR_BUSY", retryAfterSeconds: 10 }],
      }),
    );
    expect(refusal).toEqual({
      code: "GENERATOR_BUSY",
      message: "Your image generator is busy.",
      retryAfterSeconds: 10,
    });
  });

  it("is plain words for anything else", () => {
    expect(refusalOf(new Error("offline"))).toEqual({
      code: null,
      message: "offline",
      retryAfterSeconds: null,
    });
  });
});
