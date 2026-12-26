/** Rules of the house for the cargo bikes, without any call to Firebase. */

export type Span = { from: Date; to: Date };

const HOUR = 60 * 60 * 1000;

export const LONGEST_HOURS = 8;

/** A sentence for the page, or null when the span can be booked. */
export function problemWith({ from, to }: Span, now: Date): string | null {
  if (Number.isNaN(from.getTime()) || Number.isNaN(to.getTime())) return "Please choose both times.";
  if (from <= now) return "Please choose a time that is still to come.";
  if (to <= from) return "The bike has to come back after you take it.";
  if (to.getTime() - from.getTime() > LONGEST_HOURS * HOUR) {
    return `A bike can be out for ${LONGEST_HOURS} hours at most.`;
  }
  return null;
}

/** What the rider is asked to put into the box at the shed: 2 euros an hour, 10 at most. */
export function donationCents({ from, to }: Span): number {
  const hours = Math.ceil((to.getTime() - from.getTime()) / HOUR);
  return Math.min(hours * 200, 1000);
}

/** "Sat 9 Jan, 10:00 to 13:30", in the time of the town. */
export function wording({ from, to }: Span): string {
  const day = new Intl.DateTimeFormat("en-GB", {
    timeZone: "Europe/Berlin",
    weekday: "short",
    day: "numeric",
    month: "short",
  });
  const hour = new Intl.DateTimeFormat("en-GB", {
    timeZone: "Europe/Berlin",
    hour: "2-digit",
    minute: "2-digit",
  });
  return `${day.format(from)}, ${hour.format(from)} to ${hour.format(to)}`;
}
