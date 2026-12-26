/** The rules for moving and cancelling a surf lesson. The caller stores what comes back. */

const HOUR = 60 * 60 * 1000;

/** Up to this long before the lesson a guest gets the deposit back. */
export const DEPOSIT_BACK_UNTIL = 48 * HOUR;
/** Up to this long before the lesson a guest may choose another one. */
export const MOVE_UNTIL = 24 * HOUR;

export type BookingState = "booked" | "cancelled" | "surfed";

export interface Lesson {
  id: string;
  startsAt: Date;
  places: number;
  taken: number;
}

export interface Booking {
  id: string;
  lesson: Lesson;
  guests: number;
  depositCents: number;
  state: BookingState;
}

export type Outcome =
  | { changed: true; booking: Booking; refundCents: number }
  | { changed: false; reason: "over" | "too late" | "full" };

function timeLeft(lesson: Lesson, now: Date): number {
  return lesson.startsAt.getTime() - now.getTime();
}

export function cancelBooking(booking: Booking, now: Date): Outcome {
  if (booking.state !== "booked") {
    return { changed: false, reason: "over" };
  }
  const left = timeLeft(booking.lesson, now);
  if (left <= 0) {
    return { changed: false, reason: "too late" };
  }
  return {
    changed: true,
    booking: { ...booking, state: "cancelled" },
    refundCents: left >= DEPOSIT_BACK_UNTIL ? booking.depositCents : 0,
  };
}

export function moveBooking(booking: Booking, lesson: Lesson, now: Date): Outcome {
  if (booking.state !== "booked") {
    return { changed: false, reason: "over" };
  }
  if (timeLeft(booking.lesson, now) < MOVE_UNTIL || timeLeft(lesson, now) <= 0) {
    return { changed: false, reason: "too late" };
  }
  if (lesson.places - lesson.taken < booking.guests) {
    return { changed: false, reason: "full" };
  }
  return { changed: true, booking: { ...booking, lesson }, refundCents: 0 };
}
