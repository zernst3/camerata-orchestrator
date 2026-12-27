import assert from "node:assert/strict";
import { test } from "node:test";

import { nextBuses, orGoodNight, type Bus } from "../src/times.ts";

const timetable: Bus[] = [
  { line: "7", stop: "mill", towards: "Harbour", leaves: 600 },
  { line: "7", stop: "mill", towards: "Harbour", leaves: 660 },
  { line: "12", stop: "mill", towards: "Hospital", leaves: 605 },
  { line: "12", stop: "church", towards: "Hospital", leaves: 612 },
];

test("the soonest bus of the stop comes first", () => {
  const lines = nextBuses(timetable, [], "mill", 598);
  assert.deepEqual(orGoodNight(lines), ["7 Harbour 2 min", "12 Hospital 7 min", "7 Harbour 62 min"]);
});

test("a late bus moves back behind the next one", () => {
  const lines = nextBuses(timetable, [{ line: "7", minutesLate: 9, at: 595 }], "mill", 598);
  assert.deepEqual(orGoodNight(lines).slice(0, 2), ["12 Hospital 7 min", "7 Harbour 11 min"]);
});

test("after the last bus the display says so", () => {
  assert.deepEqual(orGoodNight(nextBuses(timetable, [], "mill", 1300)), ["No more buses today"]);
});
