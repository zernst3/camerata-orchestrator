import { drawLine } from "../draw.ts";

export interface HourOfWind {
  hour: string;
  metresPerSecond: number;
}

/** The mean wind of each hour in kilometres per hour. */
export function wind(hours: HourOfWind[]): string {
  return drawLine(
    hours.map((hour) => hour.metresPerSecond * 3.6),
    480,
    160,
  );
}
