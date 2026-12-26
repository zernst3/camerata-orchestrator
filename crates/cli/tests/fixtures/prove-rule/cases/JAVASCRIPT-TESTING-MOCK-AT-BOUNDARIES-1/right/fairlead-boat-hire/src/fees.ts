export type Boat = "rowing-boat" | "canoe" | "day-sailer";

interface Rate {
  /** The first hour, in cents. */
  firstHour: number;
  /** Every hour after it. */
  laterHour: number;
  /** Every started half hour after the agreed time. */
  lateHalfHour: number;
}

const rates: Record<Boat, Rate> = {
  "rowing-boat": { firstHour: 1800, laterHour: 1200, lateHalfHour: 750 },
  canoe: { firstHour: 1500, laterHour: 1000, lateHalfHour: 600 },
  "day-sailer": { firstHour: 4500, laterHour: 3500, lateHalfHour: 2000 },
};

const HALF_HOUR = 30 * 60 * 1000;
/** Nobody pays for the minutes it takes to tie up. */
const GRACE = 10 * 60 * 1000;

export function hireFee(boat: Boat, hours: number): number {
  const rate = rates[boat];
  return rate.firstHour + rate.laterHour * (hours - 1);
}

export function lateFee(boat: Boat, dueAt: Date, returnedAt: Date): number {
  const late = returnedAt.getTime() - dueAt.getTime();
  if (late <= GRACE) {
    return 0;
  }
  return Math.ceil(late / HALF_HOUR) * rates[boat].lateHalfHour;
}
