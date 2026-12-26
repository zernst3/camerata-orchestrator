import assert from "node:assert/strict";
import { test } from "node:test";

import { rainfall } from "../src/charts/rainfall.ts";
import { wind } from "../src/charts/wind.ts";
import { chart } from "../src/draw.ts";

test("rain is shown in millimetres, with a bar for each day that has a reading", () => {
  const picture = rainfall([
    { day: "1 May", tips: 0 },
    { day: "2 May", tips: 62 },
    { day: "3 May", tips: null },
  ]);
  assert.match(picture, /<title>Rain for each day<\/title>/);
  assert.match(picture, />12\.4 mm</);
  assert.equal(picture.match(/<rect /g)?.length, 2);
});

test("wind is drawn from its readings", () => {
  const morning = (last: number) =>
    wind([
      { hour: "06:00", metresPerSecond: 2 },
      { hour: "07:00", metresPerSecond: 4 },
      { hour: "08:00", metresPerSecond: last },
    ]);
  assert.match(morning(3), /stroke="currentColor"/);
  assert.doesNotMatch(morning(3), /NaN/);
  assert.notEqual(morning(3), morning(2));
});

test("a chart without readings says so", () => {
  const picture = chart([{ at: "1 May", value: null }], { title: "Sun", unit: "h", kind: "bars" });
  assert.match(picture, /No readings/);
});
