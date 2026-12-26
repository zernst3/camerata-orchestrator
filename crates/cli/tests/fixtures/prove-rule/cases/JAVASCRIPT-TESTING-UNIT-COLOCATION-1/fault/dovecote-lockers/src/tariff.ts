export interface Parcel {
  /** Centimeters. */
  length: number;
  width: number;
  height: number;
  /** Days in the locker. */
  days: number;
}

export type LockerSize = "small" | "medium" | "large";

interface Locker {
  size: LockerSize;
  /** The inside of the locker, longest side first, in centimeters. */
  inside: [number, number, number];
  centsPerDay: number;
}

const lockers: Locker[] = [
  { size: "small", inside: [45, 35, 10], centsPerDay: 150 },
  { size: "medium", inside: [45, 35, 22], centsPerDay: 240 },
  { size: "large", inside: [60, 45, 40], centsPerDay: 390 },
];

const DAYS_FREE = 1;
const LONGEST_STAY = 14;

export interface Quote {
  size: LockerSize;
  cents: number;
}

function smallestLocker(parcel: Parcel): Locker | undefined {
  const sides = [parcel.length, parcel.width, parcel.height].sort((a, b) => b - a);
  return lockers.find(({ inside }) => inside.every((room, n) => (sides[n] ?? 0) <= room));
}

/** The smallest locker the parcel fits in, whichever way it is turned. */
export function lockerFor(parcel: Parcel): LockerSize | undefined {
  return smallestLocker(parcel)?.size;
}

/** What the stay costs, or undefined when the parcel or its stay is too long for the lockers. */
export function quote(parcel: Parcel): Quote | undefined {
  const locker = smallestLocker(parcel);
  if (!locker || parcel.days > LONGEST_STAY) {
    return undefined;
  }
  const paidDays = Math.max(0, parcel.days - DAYS_FREE);
  return { size: locker.size, cents: paidDays * locker.centsPerDay };
}
