import { describe, expect, it } from "vitest";
import {
  objectiveProgress,
  type ObjectiveRecord,
  type ObjectiveTaskRecord,
} from "./objectives";

const task = (
  status: ObjectiveTaskRecord["status"],
  optional = false,
): ObjectiveTaskRecord => ({
  id: crypto.randomUUID(),
  objectiveId: "o",
  title: "t",
  body: "",
  bodyHtml: "",
  optional,
  hidden: false,
  status,
  statusChangedAt: null,
  position: 0,
  shownTo: [],
  secret: false,
});

const objective = (tasks: ObjectiveTaskRecord[]) =>
  ({ tasks }) as unknown as ObjectiveRecord;

describe("objectiveProgress (spec 106 FR-012)", () => {
  it("counts the cleared required steps out of the required ones", () => {
    expect(
      objectiveProgress(
        objective([task("CLEARED"), task("OPEN"), task("FAILED")]),
      ),
    ).toEqual({ done: 1, required: 3 });
  });

  it("leaves optional steps out, cleared or not", () => {
    expect(
      objectiveProgress(
        objective([task("CLEARED", true), task("OPEN", true), task("OPEN")]),
      ),
    ).toEqual({ done: 0, required: 1 });
  });

  it("has nothing to count without steps", () => {
    expect(objectiveProgress(objective([]))).toEqual({ done: 0, required: 0 });
  });
});
