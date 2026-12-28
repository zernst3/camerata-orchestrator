"use strict";

const { countVisit, daysLeft, refundCents, sellPass } = require("../src/passes");

function passWith(changes) {
  return {
    id: "5b0c6f0e-52a4-4b0e-9d0c-0a4f6d1f7a11",
    kind: "tenEntries",
    member: "m-208",
    entries: 7,
    soldAt: "2027-09-30T16:20:00.000Z",
    validUntil: "2028-09-29T16:20:00.000Z",
    ...changes,
  };
}

afterEach(() => {
  jest.useRealTimers();
});

describe("sellPass", () => {
  test("gives every pass an id of its own", () => {
    const first = sellPass("month", "m-208");
    const second = sellPass("month", "m-208");

    expect(first.id).not.toBe(second.id);
  });

  test("ends a month pass thirty days after the sale", () => {
    const pass = sellPass("month", "m-208");

    const length = Date.parse(pass.validUntil) - Date.parse(pass.soldAt);
    expect(length).toBe(30 * 24 * 60 * 60 * 1000);
  });

  test("refuses a kind that is not for sale", () => {
    expect(() => sellPass("decade", "m-208")).toThrow(RangeError);
  });
});

describe("countVisit", () => {
  test("takes one entry off the pass", () => {
    jest.useFakeTimers({ now: new Date("2027-11-06T18:00:00Z") });
    const pass = passWith({ entries: 7 });

    const visit = countVisit(pass);

    expect(visit).toEqual({ covered: true, pass: { ...pass, entries: 6 } });
  });

  test("refuses a pass from the moment it runs out", () => {
    jest.useFakeTimers({ now: new Date("2028-09-29T16:20:00Z") });

    const visit = countVisit(passWith({ entries: 3 }));

    expect(visit).toEqual({ covered: false, reason: "run out" });
  });

  test("refuses a pass whose entries are used up", () => {
    jest.useFakeTimers({ now: new Date("2027-12-01T10:00:00Z") });

    const visit = countVisit(passWith({ entries: 0 }));

    expect(visit).toEqual({ covered: false, reason: "no entries left" });
  });
});

describe("daysLeft", () => {
  test("counts a day that has begun", () => {
    const pass = passWith({ validUntil: "2026-04-10T12:00:00.000Z" });

    expect(daysLeft(pass, new Date("2026-04-08T18:00:00Z"))).toBe(2);
  });

  test("is nothing after the last day", () => {
    const pass = passWith({ validUntil: "2026-04-10T12:00:00.000Z" });

    expect(daysLeft(pass, new Date("2026-05-01T09:00:00Z"))).toBe(0);
  });
});

describe("refundCents", () => {
  test("pays the unused half of a month without the fee", () => {
    const pass = passWith({
      kind: "month",
      entries: null,
      validUntil: "2026-03-31T09:00:00.000Z",
    });

    expect(refundCents(pass, new Date("2026-03-16T09:00:00Z"))).toBe(2450);
  });

  test("pays no more than the entries that are left", () => {
    const pass = passWith({ entries: 2 });

    expect(refundCents(pass, new Date("2027-10-10T12:00:00Z"))).toBe(1700);
  });
});
