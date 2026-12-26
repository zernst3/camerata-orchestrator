import { defineConfig, devices } from "@playwright/test";

const pipeline = Boolean(process.env.CI);

export default defineConfig({
  testDir: "checks",
  fullyParallel: true,
  forbidOnly: pipeline,
  retries: pipeline ? 1 : 0,
  reporter: pipeline ? [["github"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: process.env.CATALOGUE_URL ?? "http://localhost:4300",
    locale: "en-GB",
    timezoneId: "Europe/London",
    trace: "on-first-retry",
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
    { name: "phone", use: { ...devices["Pixel 7"] } },
  ],
});
