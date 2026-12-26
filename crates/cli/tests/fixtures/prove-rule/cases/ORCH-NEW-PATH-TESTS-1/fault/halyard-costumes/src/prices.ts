/** Days are written as `2027-02-14`, amounts are whole pence. */

const DAY = 24 * 60 * 60 * 1000;

/** The number of days from one to the other. The same day gives 0. */
export function daysBetween(first: string, last: string): number {
  return Math.round((Date.parse(last) - Date.parse(first)) / DAY);
}

/**
 * The first day costs the full rate and each further day half of it. A run of a week or longer has a
 * tenth off the whole.
 */
export function priceFor(dayRate: number, first: string, last: string): number {
  const days = daysBetween(first, last) + 1;
  const price = dayRate + ((days - 1) * dayRate) / 2;
  return Math.round(days >= 7 ? price * 0.9 : price);
}

/**
 * What a customer gets back who cancels: everything until two weeks before the first day, half until
 * three days before it, and nothing after that.
 */
export function refundFor(price: number, first: string, today: string): number {
  const ahead = daysBetween(today, first);
  if (ahead >= 14) {
    return price;
  }
  return ahead >= 3 ? Math.floor(price / 2) : 0;
}
