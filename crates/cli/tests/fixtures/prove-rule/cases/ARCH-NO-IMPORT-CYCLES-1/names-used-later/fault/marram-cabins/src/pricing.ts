import { findCabin } from "./cabins.js";
import type { Cabin } from "./catalogue.js";

export type SeasonName = "winter" | "shoulder" | "summer";

const SEASON_PERCENT: Record<SeasonName, number> = { winter: 80, shoulder: 100, summer: 135 };

const DAY_MS = 86_400_000;
const LINEN_CENTS = 1_400;

export type Quote = { nights: number; stayCents: number; linenCents: number; totalCents: number };
export type Stay = { cabinId: string; from: string; to: string; guests: number };

function seasonOf(night: Date): SeasonName {
  const month = night.getUTCMonth() + 1;
  if (month >= 11 || month <= 2) {
    return "winter";
  }
  return month >= 6 && month <= 8 ? "summer" : "shoulder";
}

function nightCents(cabin: Cabin, season: SeasonName): number {
  return Math.round((cabin.nightCents * SEASON_PERCENT[season]) / 100);
}

/** The cheapest night of the year, for the "from" price on the overview. */
export function lowestNightCents(cabin: Cabin): number {
  const open = (Object.keys(SEASON_PERCENT) as SeasonName[]).filter(
    (season) => !cabin.closedIn.includes(season),
  );
  return Math.min(...open.map((season) => nightCents(cabin, season)));
}

/** The price of a stay, or null when the cabin is too small, unknown or closed on one night. */
export function quoteFor(stay: Stay): Quote | null {
  const cabin = findCabin(stay.cabinId);
  const nights = (Date.parse(stay.to) - Date.parse(stay.from)) / DAY_MS;
  if (!cabin || stay.guests > cabin.sleeps || nights < 2 || nights > 28) {
    return null;
  }
  let stayCents = 0;
  for (let n = 0; n < nights; n += 1) {
    const season = seasonOf(new Date(Date.parse(stay.from) + n * DAY_MS));
    if (cabin.closedIn.includes(season)) {
      return null;
    }
    stayCents += nightCents(cabin, season);
  }
  const linenCents = stay.guests * LINEN_CENTS;
  return { nights, stayCents, linenCents, totalCents: stayCents + linenCents };
}
