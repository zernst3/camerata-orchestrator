import { expect, it } from "vitest";

import { workingDay } from "../src/calendar.js";

it("takes bicycles in on a Saturday and not on a Sunday", () => {
  expect(workingDay("2026-04-18")).toBe(true);
  expect(workingDay("2026-04-19")).toBe(false);
});

it("is closed at Christmas and on New Year's Day", () => {
  expect(["2026-12-25", "2026-12-26", "2027-01-01"].map(workingDay)).toEqual([false, false, false]);
});
