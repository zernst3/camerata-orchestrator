import express from "express";
import { invoices, users } from "./services";

export const api = express.Router();

api.get("/users/:id", async (req, res) => {
  const user = await users.find(req.params.id);
  if (!user) return res.status(404).send("No such user");
  return res.json(user);
});

api.get("/invoices/:id", async (req, res) => {
  const invoice = await invoices.find(req.params.id);
  if (!invoice) return res.status(404).json({ reason: "missing", invoice: req.params.id });
  return res.json(invoice);
});
