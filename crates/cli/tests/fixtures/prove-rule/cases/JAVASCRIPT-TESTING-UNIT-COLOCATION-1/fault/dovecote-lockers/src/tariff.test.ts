import { describe, expect, it } from "vitest";

import { lockerFor } from "./tariff.js";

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
