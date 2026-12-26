/** Times are minutes after midnight on the day in question, so 570 is half past nine. */
export interface Span {
  from: number;
  to: number;
}

export interface Shift extends Span {
  midwife: string;
  /** Times in the shift away from the clinic, such as a home visit. */
  away: Span[];
}

const STEP = 15;

const overlap = (one: Span, other: Span) => one.from < other.to && other.from < one.to;

/** The times at which an appointment of this length could begin, a quarter of an hour apart. */
export function freeTimes(shift: Shift, booked: Span[], length: number): number[] {
  const taken = [...shift.away, ...booked];
  const free: number[] = [];
  for (let from = Math.ceil(shift.from / STEP) * STEP; from + length <= shift.to; from += STEP) {
    const wanted = { from, to: from + length };
    if (!taken.some((span) => overlap(span, wanted))) {
      free.push(from);
    }
  }
  return free;
}

export function clock(minutes: number): string {
  const hour = String(Math.floor(minutes / 60)).padStart(2, "0");
  return `${hour}:${String(minutes % 60).padStart(2, "0")}`;
}
