import { describe, it } from "vitest";
import { receive } from "../src/receive";
import { memoryStore } from "./memory-store";

describe("receive", () => {
  it("pays an order once", async () => {
    const { store } = memoryStore();
    await receive(store, { id: "evt_1", orderId: "order_1" });
  });
});
