import { Router } from "express";
import { bookingsOf, cancelBooking } from "../repositories/bookings";
import { requireUser } from "../auth";

export const bookings = Router();

bookings.get("/bookings", requireUser, async (req, res) => {
  res.json(await bookingsOf(req.user.id));
});

bookings.delete("/bookings/:id", requireUser, async (req, res) => {
  await cancelBooking(req.params.id, req.user.id);
  res.status(204).end();
});
