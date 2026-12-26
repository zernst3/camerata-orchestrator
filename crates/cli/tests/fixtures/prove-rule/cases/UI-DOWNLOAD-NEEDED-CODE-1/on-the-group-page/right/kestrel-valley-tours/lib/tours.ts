/** The tours of the season. The office changes them here once a year. */
export interface Tour {
  slug: string;
  name: string;
  days: number;
  kilometres: number;
  climb: number;
  /** For one person in a shared room, in euros. */
  price: number;
  text: string;
}

export const SEASON = 2026;

export const tours: Tour[] = [
  {
    slug: "river-and-orchards",
    name: "River and orchards",
    days: 4,
    kilometres: 165,
    climb: 780,
    price: 490,
    text: "Flat days along the water with a long lunch under the apple trees.",
  },
  {
    slug: "three-passes",
    name: "Three passes",
    days: 6,
    kilometres: 410,
    climb: 7_900,
    price: 890,
    text: "The classic for strong legs: one pass every second day and a van for the luggage.",
  },
  {
    slug: "gravel-and-chapels",
    name: "Gravel and chapels",
    days: 5,
    kilometres: 280,
    climb: 3_600,
    price: 720,
    text: "Old forest roads from chapel to chapel, far away from the traffic.",
  },
  {
    slug: "first-long-weekend",
    name: "First long weekend",
    days: 3,
    kilometres: 120,
    climb: 540,
    price: 360,
    text: "For everybody who has never slept away from home with a bike.",
  },
];

export const GROUP_SIZE = { min: 8, max: 24 };

/** A group of 16 or more rides for a tenth less. */
export function groupPrice(tour: Tour, riders: number): number {
  const full = tour.price * riders;
  return riders >= 16 ? Math.round(full * 0.9) : full;
}

const euro = new Intl.NumberFormat("en-IE", {
  style: "currency",
  currency: "EUR",
  maximumFractionDigits: 0,
});

export function euros(amount: number): string {
  return euro.format(amount);
}
