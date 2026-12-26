import { describe, expect, it } from "vitest";

import { lockerFor, quote } from "./tariff.js";

describe("lockerFor", () => {
  it("takes the smallest locker the parcel fits in", () => {
    expect(lockerFor({ length: 30, width: 20, height: 8, days: 1 })).toBe("small");
    expect(lockerFor({ length: 30, width: 20, height: 18, days: 1 })).toBe("medium");
    expect(lockerFor({ length: 55, width: 20, height: 8, days: 1 })).toBe("large");
  });

  it("turns the parcel until it fits", () => {
    expect(lockerFor({ length: 8, width: 44, height: 34, days: 1 })).toBe("small");
  });

  it("has no locker for a pair of skis", () => {
    expect(lockerFor({ length: 180, width: 20, height: 10, days: 1 })).toBeUndefined();
  });
});

describe("quote", () => {
  it("asks nothing for the first day", () => {
    expect(quote({ length: 30, width: 20, height: 8, days: 1 })).toEqual({
      size: "small",
      cents: 0,
    });
  });

  it("asks for every day after it by the size of the locker", () => {
    expect(quote({ length: 55, width: 40, height: 30, days: 4 })?.cents).toBe(1170);
  });

  it("takes no parcel for longer than two weeks", () => {
    expect(quote({ length: 30, width: 20, height: 8, days: 15 })).toBeUndefined();
  });
});
