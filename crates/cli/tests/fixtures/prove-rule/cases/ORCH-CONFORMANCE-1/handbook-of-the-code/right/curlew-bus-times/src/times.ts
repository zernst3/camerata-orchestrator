import { withDelays, type Report } from "./delays.ts";

export interface Bus {
  line: string;
  stop: string;
  towards: string;
  /** Minutes since midnight. A bus after midnight has more than 1440. */
  leaves: number;
}

export interface Line {
  text: string;
  inMinutes: number;
}

/** The displays have room for four lines. */
const LINES = 4;

export function nextBuses(timetable: Bus[], reports: Report[], stop: string, now: number): Line[] {
  const here = timetable.filter((bus) => bus.stop === stop);
  return withDelays(here, reports, now)
    .filter((bus) => bus.leaves >= now)
    .sort((a, b) => a.leaves - b.leaves)
    .slice(0, LINES)
    .map((bus) => ({
      text: `${bus.line} ${bus.towards}`.slice(0, 24),
      inMinutes: bus.leaves - now,
    }));
}

/** What stands on the display when nothing leaves any more. */
export function orGoodNight(lines: Line[]): string[] {
  if (lines.length === 0) {
    return ["No more buses today"];
  }
  return lines.map(({ text, inMinutes }) =>
    inMinutes === 0 ? `${text} now` : `${text} ${inMinutes} min`,
  );
}
