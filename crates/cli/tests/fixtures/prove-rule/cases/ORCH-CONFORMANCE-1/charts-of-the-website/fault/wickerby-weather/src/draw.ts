export interface Point {
  /** What stands below the point, such as a day or an hour. */
  at: string;
  /** `null` while the station didn't send anything. */
  value: number | null;
}

export interface ChartOptions {
  title: string;
  unit: string;
  kind: "line" | "bars";
}

const WIDTH = 480;
const HEIGHT = 160;
const LEFT = 40;
const BOTTOM = 20;

const escaped = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const short = (value: number) => String(Math.round(value * 10) / 10);

/**
 * A line without a title or a scale.
 *
 * @deprecated Use `chart`. Screen readers say nothing about this one.
 */
export function drawLine(values: number[], width: number, height: number): string {
  const lowest = Math.min(...values);
  const range = Math.max(...values) - lowest || 1;
  const step = width / Math.max(values.length - 1, 1);
  const points = values.map(
    (value, n) => `${short(n * step)},${short(height - ((value - lowest) / range) * height)}`,
  );
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}">` +
    `<polyline fill="none" stroke="currentColor" points="${points.join(" ")}"/></svg>`
  );
}

/** A picture with a title, the highest and lowest value at the side and a gap where nothing came. */
export function chart(points: Point[], options: ChartOptions): string {
  const values = points.flatMap((point) => (point.value === null ? [] : [point.value]));
  const title = `<title>${escaped(options.title)}</title>`;
  const open = `<svg xmlns="http://www.w3.org/2000/svg" role="img" viewBox="0 0 ${WIDTH} ${HEIGHT}">`;
  if (values.length === 0) {
    return `${open}${title}<text x="${LEFT}" y="${HEIGHT / 2}">No readings</text></svg>`;
  }

  // Bars grow from zero, or a rainy day would look like a dry one.
  const lowest = options.kind === "bars" ? Math.min(0, ...values) : Math.min(...values);
  const highest = Math.max(...values);
  const range = highest - lowest || 1;
  const step = (WIDTH - LEFT) / points.length;
  const x = (n: number) => LEFT + (n + 0.5) * step;
  const y = (value: number) => 10 + (1 - (value - lowest) / range) * (HEIGHT - BOTTOM - 10);

  const marks = points.map((point, n) => {
    if (point.value === null) {
      return "";
    }
    if (options.kind === "bars") {
      const top = y(Math.max(point.value, 0));
      const height = Math.abs(y(0) - y(point.value));
      return `<rect x="${short(x(n) - step * 0.4)}" y="${short(top)}" width="${short(step * 0.8)}" height="${short(height)}"/>`;
    }
    const before = points[n - 1]?.value ?? null;
    return before === null
      ? `<circle cx="${short(x(n))}" cy="${short(y(point.value))}" r="1.5"/>`
      : `<line x1="${short(x(n - 1))}" y1="${short(y(before))}" x2="${short(x(n))}" y2="${short(y(point.value))}" stroke="currentColor"/>`;
  });
  const scale =
    `<text x="0" y="16">${short(highest)} ${escaped(options.unit)}</text>` +
    `<text x="0" y="${HEIGHT - BOTTOM}">${short(lowest)}</text>`;
  const ends =
    `<text x="${LEFT}" y="${HEIGHT - 4}">${escaped(points[0].at)}</text>` +
    `<text x="${WIDTH}" y="${HEIGHT - 4}" text-anchor="end">${escaped(points[points.length - 1].at)}</text>`;
  return `${open}${title}${scale}${ends}${marks.join("")}</svg>`;
}
