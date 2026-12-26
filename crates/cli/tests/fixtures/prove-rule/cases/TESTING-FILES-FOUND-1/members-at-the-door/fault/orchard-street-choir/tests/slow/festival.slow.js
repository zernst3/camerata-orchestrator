"use strict";

/** The seating plan of the choir festival, with every choir of the county on one stage. */
const { seatingPlan } = require("../../src/members");

const VOICES = ["soprano", "alto", "tenor", "bass"];

test("gives every one of four thousand singers a seat", () => {
  const singers = Array.from({ length: 4000 }, (_, n) => ({
    id: `s-${n}`,
    name: `Singer${n % 1500} Number${n}`,
    voice: VOICES[n % 4],
    heightCm: 150 + (n % 45),
  }));

  const rows = seatingPlan(singers, 50);

  expect(rows).toHaveLength(80);
  expect(rows.flat()).toHaveLength(4000);
});
