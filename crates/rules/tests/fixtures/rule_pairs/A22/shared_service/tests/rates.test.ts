import { expect, it } from "vitest";
import { fetchRate } from "../src/rates";

it("reads the rate of a currency", async () => {
  const rate = await fetchRate("https://rates.example.com/latest", "CHF");

  expect(rate).toBeGreaterThan(0.8);
  expect(rate).toBeLessThan(1.1);
});
