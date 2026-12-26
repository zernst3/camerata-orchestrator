import { describe, expect, test } from "vitest";

import { donationCents, problemWith, wording } from "../src/hours";

const now = new Date("2027-01-04T08:00:00Z");
const at = (time: string) => new Date(`2027-01-09T${time}:00Z`);

describe("the span of a booking", () => {
  test("three hours on Saturday can be booked", () => {
    expect(problemWith({ from: at("09:00"), to: at("12:00") }, now)).toBeNull();
  });

  test("a time that is over is refused", () => {
    const later = new Date("2027-01-10T08:00:00Z");
    expect(problemWith({ from: at("09:00"), to: at("12:00") }, later)).toMatch(/still to come/);
  });

  test("the bike comes back after it left, and within eight hours", () => {
    expect(problemWith({ from: at("12:00"), to: at("09:00") }, now)).toMatch(/after you take it/);
    expect(problemWith({ from: at("09:00"), to: at("17:00") }, now)).toBeNull();
    expect(problemWith({ from: at("09:00"), to: at("17:01") }, now)).toMatch(/8 hours/);
  });

  test("a field that was left empty is named", () => {
    expect(problemWith({ from: new Date(""), to: at("12:00") }, now)).toMatch(/both times/);
  });
});

describe("the donation", () => {
  test("each started hour counts", () => {
    expect(donationCents({ from: at("09:00"), to: at("10:30") })).toBe(400);
  });

  test("a long ride costs no more than five hours", () => {
    expect(donationCents({ from: at("09:00"), to: at("16:00") })).toBe(1000);
  });
});

test("the page shows the time of the town", () => {
  expect(wording({ from: at("09:00"), to: at("12:30") })).toBe("Sat 9 Jan, 10:00 to 13:30");
});
