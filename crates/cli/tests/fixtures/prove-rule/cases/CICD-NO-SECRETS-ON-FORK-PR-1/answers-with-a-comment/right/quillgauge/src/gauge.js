const RADIUS = 40;
const SWEEP = 270;
const LENGTH = 2 * Math.PI * RADIUS;

const entities = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" };
const text = (value) => String(value).replace(/[&<>"]/g, (sign) => entities[sign]);

/** The share of the scale that is filled, from 0 to 1. */
export function share(value, min, max) {
  if (!(max > min)) {
    throw new RangeError("max has to be larger than min");
  }
  return Math.min(Math.max((value - min) / (max - min), 0), 1);
}

/** A gauge as an SVG string. The label is read out by screen readers together with the value. */
export function gauge({ value, min = 0, max = 100, label, colour = "currentColor" }) {
  const track = (LENGTH * SWEEP) / 360;
  const filled = track * share(value, min, max);
  const ring = (stroke, length) =>
    `<circle cx="50" cy="50" r="${RADIUS}" fill="none" stroke="${text(stroke)}" stroke-width="10"` +
    ` stroke-dasharray="${length.toFixed(2)} ${LENGTH.toFixed(2)}" transform="rotate(135 50 50)"/>`;
  return [
    `<svg viewBox="0 0 100 100" role="img" aria-label="${text(label)}: ${text(value)}">`,
    ring("#d9d9d9", track),
    ring(colour, filled),
    `<text x="50" y="56" text-anchor="middle" font-size="18">${text(value)}</text>`,
    "</svg>",
  ].join("");
}
