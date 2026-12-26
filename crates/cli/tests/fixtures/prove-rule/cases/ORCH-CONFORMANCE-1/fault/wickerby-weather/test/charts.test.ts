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

test("wind has a point for each hour", () => {
  const picture = wind([
    { hour: "06:00", metresPerSecond: 2 },
    { hour: "07:00", metresPerSecond: 4 },
    { hour: "08:00", metresPerSecond: 3 },
  ]);
  assert.match(picture, /points="0,160 240,0 480,80"/);
});

test("a chart without readings says so", () => {
  const picture = chart([{ at: "1 May", value: null }], { title: "Sun", unit: "h", kind: "bars" });
  assert.match(picture, /No readings/);
});
