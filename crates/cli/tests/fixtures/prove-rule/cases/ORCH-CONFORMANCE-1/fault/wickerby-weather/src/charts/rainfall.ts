import { chart } from "../draw.ts";

export interface DayOfRain {
  day: string;
  /** Tips of the little bucket in the gauge. One is a fifth of a millimetre. */
  tips: number | null;
}

/** The rain of each day in millimetres. */
export function rainfall(days: DayOfRain[]): string {
  const points = days.map(({ day, tips }) => ({ at: day, value: tips === null ? null : tips / 5 }));
  return chart(points, { title: "Rain for each day", unit: "mm", kind: "bars" });
}
