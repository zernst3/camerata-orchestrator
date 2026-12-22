import express from "express";
import { charges, emails } from "./services";

export const orders = express.Router();

orders.post("/orders/:id/charge", async (req, res) => {
  const charge = await charges.create(req.params.id);
  return res.status(201).json(charge);
});

// Sends the receipt again on every call.
orders.put("/orders/:id/receipt", async (req, res) => {
  await emails.sendReceipt(req.params.id);
  return res.status(204).end();
});
