import type { Bus } from "./times.ts";

/** What the driver's tablet says: this line is so many minutes behind. */
export interface Report {
  line: string;
  minutesLate: number;
  at: number;
}

const COUNTS_FOR = 10;

export function withDelays(buses: Bus[], reports: Report[], now: number): Bus[] {
  const latest = new Map<string, Report>();
  for (const report of reports) {
    const known = latest.get(report.line);
    if (now - report.at <= COUNTS_FOR && (!known || known.at < report.at)) {
      latest.set(report.line, report);
    }
  }
  return buses.map((bus) => ({
    ...bus,
    leaves: bus.leaves + (latest.get(bus.line)?.minutesLate ?? 0),
  }));
}
