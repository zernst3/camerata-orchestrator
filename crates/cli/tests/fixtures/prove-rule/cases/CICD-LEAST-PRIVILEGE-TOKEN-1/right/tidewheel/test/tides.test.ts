import { describe, expect, it } from "vitest";

import { floats, heightAt } from "../src/tides.js";

const low = { at: new Date("2026-04-18T06:00:00Z"), height: 0.6 };
const high = { at: new Date("2026-04-18T12:00:00Z"), height: 4.2 };

describe("heightAt", () => {
  it("gives the heights of the table at both turns", () => {
    expect(heightAt(low, high, low.at)).toBeCloseTo(0.6);
    expect(heightAt(low, high, high.at)).toBeCloseTo(4.2);
  });

  it("has run a quarter of the range after two hours of six", () => {
    expect(heightAt(low, high, new Date("2026-04-18T08:00:00Z"))).toBeCloseTo(1.5);
  });

  it("falls when the second turn is the low one", () => {
    const next = { at: new Date("2026-04-18T18:00:00Z"), height: 0.6 };
    expect(heightAt(high, next, new Date("2026-04-18T15:00:00Z"))).toBeCloseTo(2.4);
  });

  it("refuses a time outside the two turns", () => {
    expect(() => heightAt(low, high, new Date("2026-04-18T13:00:00Z"))).toThrow(RangeError);
  });
});

describe("floats", () => {
  const nine = new Date("2026-04-18T09:00:00Z");

  it("counts the water above datum and the spare depth", () => {
    expect(floats(0.2, 1.8, 0.5, [low, high], nine)).toBe(true);
    expect(floats(0.2, 1.8, 1, [low, high], nine)).toBe(false);
  });
});
