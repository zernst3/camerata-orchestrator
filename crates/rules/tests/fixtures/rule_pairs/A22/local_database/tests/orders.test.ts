import { expect, it } from "vitest";
import { db } from "../src/db";
import { placeOrder } from "../src/orders";

it("keeps one order per cart", async () => {
  const cartId = "6f1c1f0e-8f0c-4a53-9d0a-0c8f5f0f7a11";
  await db.query("insert into carts (id) values ($1)", [cartId]);

  const first = await placeOrder(cartId);
  const second = await placeOrder(cartId);

  expect(second).toBe(first);
});
