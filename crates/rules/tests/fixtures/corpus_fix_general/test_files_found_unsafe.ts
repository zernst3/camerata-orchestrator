// vitest.config.ts
export default defineConfig({ test: { include: ["tests/**/*.test.ts"] } });

// package.json
export const scripts = { test: "vitest run" };

// src/billing/refund.test.ts
import { it, expect } from "vitest";

it("refunds only paid orders", () => {
  expect(canRefund({ status: "open" })).toBe(false);
});
