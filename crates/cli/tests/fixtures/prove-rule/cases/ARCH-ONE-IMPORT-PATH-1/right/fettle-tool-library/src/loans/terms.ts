/** Days are written as 2026-04-30 everywhere, in the time zone of the shed. */
export type Day = string;

const LOAN_DAYS = 14;
const DAY_MS = 86_400_000;
const FEE_CENTS_PER_DAY = 30;
const HIGHEST_FEE_CENTS = 1_500;

const shedCalendar = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Dublin" });

export function today(): Day {
  return shedCalendar.format(new Date());
}

export function dueDay(from: Day): Day {
  return new Date(Date.parse(from) + LOAN_DAYS * DAY_MS).toISOString().slice(0, 10);
}

/** Whole days after the day a tool was due, and 0 while there is still time. */
export function daysLate(dueOn: Day, on: Day): number {
  return Math.max(0, (Date.parse(on) - Date.parse(dueOn)) / DAY_MS);
}

export function lateFeeCents(days: number): number {
  return Math.min(days * FEE_CENTS_PER_DAY, HIGHEST_FEE_CENTS);
}
