import { Router } from "express";
import { log } from "../lib/log";
import { createOrder, listOrders } from "../lib/orders";
import { newOrder } from "../lib/schemas";

export const orders = Router();

orders.get("/orders", async (_req, res) => {
  try {
    res.json(await listOrders({ limit: 50 }));
  } catch {
    log.error({ code: "ORDERS_LIST_FAILED" }, "could not list the orders");
    res.status(500).json({ error: { code: "INTERNAL", message: "Please try again." } });
  }
});

orders.post("/orders", async (req, res) => {
  const input = newOrder.safeParse(req.body);
  if (!input.success) {
    res.status(400).json({ error: { code: "INVALID_ORDER", message: "Check the order." } });
    return;
  }
  try {
    res.status(201).json(await createOrder(input.data));
  } catch {
    log.error({ code: "ORDER_CREATE_FAILED" }, "could not create the order");
    res.status(500).json({ error: { code: "INTERNAL", message: "Please try again." } });
  }
});
