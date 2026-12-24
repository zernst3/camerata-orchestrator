/** Anything with a start: a course, a match, a slot on a court. */
export interface Starts {
  starts_at: string | Date;
}

const time = (item: Starts) => new Date(item.starts_at).getTime();

/** The first few that start from now on, the next one first. */
export function nextUp<T extends Starts>(items: T[], count: number, now = Date.now()): T[] {
  return [...items]
    .sort((a, b) => time(a) - time(b))
    .filter((item) => time(item) >= now)
    .slice(0, count);
}

/** Whether two spans of time share a moment. Both ends are given in milliseconds. */
export function overlaps(a: { from: number; to: number }, b: { from: number; to: number }): boolean {
  return a.from < b.to && b.from < a.to;
}

/** The days of the week that holds `day`, Monday first. */
export function weekOf(day: Date): Date[] {
  const monday = new Date(Date.UTC(day.getUTCFullYear(), day.getUTCMonth(), day.getUTCDate()));
  monday.setUTCDate(monday.getUTCDate() - ((monday.getUTCDay() + 6) % 7));
  return Array.from({ length: 7 }, (_, n) => {
    const next = new Date(monday);
    next.setUTCDate(monday.getUTCDate() + n);
    return next;
  });
}
