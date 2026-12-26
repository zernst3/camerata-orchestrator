import { describe, expect, it } from "vitest";

import { atTheBakery, openingLine } from "../src/opening.ts";

describe("openingLine", () => {
  it("names the closing time while the shop is open", () => {
    expect(openingLine(3, 9 * 60)).toBe("Open until 18:00");
  });

  it("names today's opening before the shop opens", () => {
    expect(openingLine(0, 7 * 60 + 30)).toBe("Opens today at 8:00");
  });

  it("skips the closed Monday", () => {
    expect(openingLine(0, 12 * 60)).toBe("Closed, opens on Tuesday at 7:00");
  });
});

describe("atTheBakery", () => {
  it("reads the clock of the town in summer time", () => {
    expect(atTheBakery(new Date("2026-07-04T23:30:00Z"))).toEqual([0, 30]);
  });
});
