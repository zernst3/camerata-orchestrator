import { Router } from "express";
import { log } from "../lib/log";
import { cancelOrder, listOrders, orderTotal } from "../lib/orders";
import { orderId } from "../lib/schemas";

export const orders = Router();

orders.get("/orders", async (_req, res) => {
  try {
    res.json(await listOrders({ limit: 50 }));
  } catch {
    log.error({ code: "ORDERS_LIST_FAILED" }, "could not list the orders");
    res.status(500).json({ error: { code: "INTERNAL", message: "Please try again." } });
  }
});

orders.get("/orders/total", async (_req, res) => {
  try {
    res.json(await orderTotal());
  } catch {
    log.error({ code: "ORDER_TOTAL_FAILED" }, "could not add up the orders");
    res.status(500).json({ error: { code: "INTERNAL", message: "Please try again." } });
  }
});

orders.post("/orders/:id/cancel", async (req, res) => {
  try {
    await cancelOrder(orderId.parse(req.params.id));
    res.status(204).end();
  } catch {
    log.error({ code: "ORDER_CANCEL_FAILED" }, "could not cancel the orders");
    res.status(500).send("Something went wrong");
  }
});
