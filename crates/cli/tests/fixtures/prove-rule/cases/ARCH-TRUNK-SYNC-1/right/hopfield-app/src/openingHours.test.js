import assert from "node:assert/strict";
import { test } from "node:test";

import { isOpen } from "./openingHours.js";

const evening = { opens: 16 * 60, closes: 23 * 60 };
const late = { opens: 16 * 60, closes: 26 * 60 };
const hours = [null, null, evening, evening, evening, late, late];

test("a taproom is open between its hours", () => {
  assert.equal(isOpen(hours, 2, 17 * 60), true);
  assert.equal(isOpen(hours, 2, 23 * 60), false);
});

test("Friday's hours reach into Saturday morning", () => {
  assert.equal(isOpen(hours, 6, 90), true);
  assert.equal(isOpen(hours, 6, 3 * 60), false);
});

test("a day off is closed", () => {
  assert.equal(isOpen(hours, 1, 18 * 60), false);
});
