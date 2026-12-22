import { describe, expect, it } from "vitest";
import { receive } from "../src/receive";
import { memoryStore } from "./memory-store";

describe("receive", () => {
  it("should pay an order once when the event comes twice", async () => {
    const { store, paid } = memoryStore();
    const event = { id: "evt_1", orderId: "order_1" };

    expect(await receive(store, event)).toBe(true);
    expect(await receive(store, event)).toBe(false);

    expect(paid).toEqual(["order_1"]);
  });
});
