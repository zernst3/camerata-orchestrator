const closed = new Set(["12-25", "12-26", "01-01"]);

/** Whether the workshop takes bicycles in on this day (`2026-04-18`). Never on a Sunday. */
export function workingDay(day: string): boolean {
  const date = new Date(`${day}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.getUTCDay() !== 0 && !closed.has(day.slice(5));
}
