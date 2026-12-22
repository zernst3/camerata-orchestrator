import { render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { Orders } from "./orders";

vi.mock("./client-api", () => ({ apiGet: async () => [{ id: "o1", total: 12 }] }));

test("shows the orders that were loaded", async () => {
  render(<Orders />);
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(screen.getByText("12")).toBeTruthy();
});
