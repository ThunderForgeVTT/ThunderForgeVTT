import { describe, expect, it } from "vitest";
import {
  eraOf,
  formatLoreDate,
  formatLoreSpan,
  timelineOf,
} from "../loreCalendar";

const calendar = {
  months: [
    { name: "Thaw", days: 40 },
    { name: "Ember", days: 20 },
  ],
  eras: [
    { name: "Age of Ash", startYear: 900 },
    { name: "First Age", startYear: 1 },
  ],
};

describe("lore calendar", () => {
  it("names a date on the world's calendar, with its era", () => {
    expect(formatLoreDate({ year: 1042, month: 1, day: 3 }, calendar)).toBe(
      "3 Thaw 1042, Age of Ash",
    );
    expect(formatLoreDate({ year: 12, month: 2, day: null }, calendar)).toBe(
      "Ember 12, First Age",
    );
    expect(formatLoreDate({ year: -4, month: null, day: null }, calendar)).toBe(
      "-4",
    );
    expect(
      formatLoreSpan(
        { year: 1042, month: null, day: null },
        { year: 1043, month: null, day: null },
        { months: calendar.months, eras: [] },
      ),
    ).toBe("1042 – 1043");
    expect(eraOf(899, calendar.eras)?.name).toBe("First Age");
  });

  it("orders dated entries by year, naming an era where it begins", () => {
    const years = timelineOf(
      [
        { title: "Undated", dateStart: null },
        { title: "Siege", dateStart: { year: 1042, month: 2, day: null } },
        { title: "Founding", dateStart: { year: 3, month: null, day: null } },
        { title: "Fire", dateStart: { year: 1042, month: 1, day: 9 } },
        { title: "Flood", dateStart: { year: 1050, month: null, day: null } },
      ],
      calendar,
    );
    expect(
      years.map((y) => [y.year, y.era, y.entries.map((e) => e.title)]),
    ).toEqual([
      [3, "First Age", ["Founding"]],
      [1042, "Age of Ash", ["Fire", "Siege"]],
      [1050, null, ["Flood"]],
    ]);
  });
});
