// jest.config.js
export const jest = { testPathIgnorePatterns: ["/node_modules/", "/e2e/"] };

// package.json
export const scripts = { test: "jest", "test:e2e": "playwright test" };

// playwright.config.ts
export default { testDir: "./e2e" };

// e2e/checkout.spec.ts
import { test, expect } from "@playwright/test";

test("a guest can pay", async ({ page }) => {
  await page.goto("/cart");
  await page.getByRole("button", { name: "Pay" }).click();
  await expect(page.getByText("Thank you")).toBeVisible();
});
