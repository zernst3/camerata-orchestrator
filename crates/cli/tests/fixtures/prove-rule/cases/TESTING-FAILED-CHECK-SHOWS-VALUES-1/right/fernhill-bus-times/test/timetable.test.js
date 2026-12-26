import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  departures,
  isHoliday,
  minutesOf,
  nextBus,
  planOf,
  signText,
  stopTimes,
  timeOf,
} from "../src/timetable.js";

const morning = departures({ first: "7:10", last: "9:10", gap: 40 });

describe("times", () => {
  test("reads a time as minutes after midnight", () => {
    assert.strictEqual(minutesOf("7:40"), 460);
    assert.strictEqual(minutesOf("23:05"), 1385);
  });

  test("shows a bus after midnight with the time of the next day", () => {
    assert.strictEqual(timeOf(1450), "0:10");
  });

  test("refuses a text that is no time", () => {
    assert.throws(() => minutesOf("7.40"), TypeError);
  });
});

describe("departures", () => {
  test("has a bus every forty minutes, the last one included", () => {
    assert.strictEqual(morning.length, 4);
    assert.strictEqual(morning.at(-1), 550);
  });

  test("finds the next bus", () => {
    assert.strictEqual(nextBus(morning, 431), 470);
  });

  test("finds none after the last bus", () => {
    assert.strictEqual(nextBus(morning, 551), undefined);
  });

  test("refuses a gap of nothing", () => {
    assert.throws(() => departures({ first: "7:00", last: "8:00", gap: 0 }), RangeError);
  });
});

describe("stops", () => {
  const stops = [
    { name: "Fernhill Church", drive: 0 },
    { name: "Mill Bridge", drive: 6 },
    { name: "Station", drive: 11 },
  ];

  test("adds up the minutes between the stops", () => {
    assert.deepStrictEqual(stopTimes(430, stops), [
      { name: "Fernhill Church", time: 430 },
      { name: "Mill Bridge", time: 436 },
      { name: "Station", time: 447 },
    ]);
  });

  test("never comes to a stop before the one in front of it", () => {
    const times = stopTimes(430, stops).map((stop) => stop.time);

    assert.ok(times.every((time, n) => n === 0 || time >= times[n - 1]));
  });
});

describe("the plan of a day", () => {
  test("knows the holidays", () => {
    assert.ok(isHoliday("2026-05-01"));
    assert.ok(!isHoliday("2026-05-04"));
  });

  test("runs as on a Sunday on a holiday", () => {
    assert.strictEqual(planOf("2026-05-01"), "sunday");
  });

  test("tells Saturdays from the other days", () => {
    assert.deepStrictEqual(["2026-05-02", "2026-05-03", "2026-05-04"].map(planOf), [
      "saturday",
      "sunday",
      "weekday",
    ]);
  });
});

describe("the sign at the stop", () => {
  test("counts the minutes in the last hour", () => {
    assert.strictEqual(signText(morning, 418), "Next bus in 12 min");
  });

  test("shows the time when the wait is longer", () => {
    assert.strictEqual(signText(morning, 300), "Next bus at 7:10");
  });

  test("says when no bus comes any more", () => {
    assert.strictEqual(signText(morning, 600), "No more buses today");
  });
});
