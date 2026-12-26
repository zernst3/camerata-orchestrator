import { describe, expect, it } from "vitest";

import { type Booking, cancelBooking, type Lesson, moveBooking } from "./bookings";

const saturday: Lesson = {
  id: "sat-10",
  startsAt: new Date("2026-06-20T10:00:00Z"),
  places: 8,
  taken: 6,
};

const sunday: Lesson = {
  id: "sun-14",
  startsAt: new Date("2026-06-21T14:00:00Z"),
  places: 8,
  taken: 5,
};

function bookingWith(changes: Partial<Booking> = {}): Booking {
  return {
    id: "b-114",
    lesson: saturday,
    guests: 2,
    depositCents: 3000,
    state: "booked",
    ...changes,
  };
}

describe("cancelBooking", () => {
  it("gives the deposit back", () => {
    const outcome = cancelBooking(bookingWith(), new Date("2026-06-18T10:00:00Z"));

    expect(outcome).toMatchObject({ changed: true, refundCents: 3000 });
  });

  it("marks the booking as cancelled", () => {
    const outcome = cancelBooking(bookingWith(), new Date("2026-06-15T08:00:00Z"));

    expect(outcome).toMatchObject({ changed: true, booking: { id: "b-114", state: "cancelled" } });
  });

  it("keeps the deposit in the last two days before the lesson", () => {
    const outcome = cancelBooking(bookingWith(), new Date("2026-06-18T10:00:01Z"));

    expect(outcome).toMatchObject({ changed: true, refundCents: 0 });
  });

  it("refuses once the lesson has begun", () => {
    const outcome = cancelBooking(bookingWith(), new Date("2026-06-20T10:00:00Z"));

    expect(outcome).toEqual({ changed: false, reason: "too late" });
  });

  it("leaves a finished booking alone", () => {
    const outcome = cancelBooking(
      bookingWith({ state: "surfed" }),
      new Date("2026-06-22T09:00:00Z"),
    );

    expect(outcome).toEqual({ changed: false, reason: "over" });
  });
});

describe("moveBooking", () => {
  it("puts the guests into the other lesson and keeps the deposit", () => {
    const outcome = moveBooking(bookingWith(), sunday, new Date("2026-06-17T12:00:00Z"));

    expect(outcome).toMatchObject({
      changed: true,
      booking: { lesson: { id: "sun-14" }, depositCents: 3000 },
      refundCents: 0,
    });
  });

  it("refuses in the last two days before the booked lesson", () => {
    const outcome = moveBooking(bookingWith(), sunday, new Date("2026-06-18T10:00:01Z"));

    expect(outcome).toEqual({ changed: false, reason: "too late" });
  });

  it("refuses when the other lesson has too few places", () => {
    const outcome = moveBooking(
      bookingWith({ guests: 4 }),
      sunday,
      new Date("2026-06-17T12:00:00Z"),
    );

    expect(outcome).toEqual({ changed: false, reason: "full" });
  });

  it("leaves a finished booking alone", () => {
    const outcome = moveBooking(
      bookingWith({ state: "cancelled" }),
      sunday,
      new Date("2026-06-17T12:00:00Z"),
    );

    expect(outcome).toEqual({ changed: false, reason: "over" });
  });
});
