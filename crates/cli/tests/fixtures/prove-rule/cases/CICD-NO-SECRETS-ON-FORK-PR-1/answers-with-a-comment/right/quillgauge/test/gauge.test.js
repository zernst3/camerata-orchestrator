import { describe, expect, it } from "vitest";

import { gauge, share } from "../src/gauge.js";

describe("share", () => {
  it("counts from the lower end of the scale", () => {
    expect(share(15, 10, 20)).toBe(0.5);
  });

  it("stays on the scale", () => {
    expect(share(-5, 0, 10)).toBe(0);
    expect(share(50, 0, 10)).toBe(1);
  });

  it("refuses a scale without a length", () => {
    expect(() => share(1, 3, 3)).toThrow(RangeError);
  });
});

describe("gauge", () => {
  it("fills three quarters of a circle at the most", () => {
    expect(gauge({ value: 100, label: "Tank" })).toContain('stroke-dasharray="188.50 251.33"');
  });

  it("writes the label as text", () => {
    expect(gauge({ value: 1, label: "<b>" })).toContain('aria-label="&lt;b&gt;: 1"');
  });
});
