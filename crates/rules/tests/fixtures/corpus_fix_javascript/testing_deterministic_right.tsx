import { render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { Orders } from "./orders";

vi.mock("./client-api", () => ({ apiGet: async () => [{ id: "o1", total: 12 }] }));

test("shows the orders that were loaded", async () => {
  render(<Orders />);
  await waitFor(() => expect(screen.getByText("12")).toBeTruthy());
});
