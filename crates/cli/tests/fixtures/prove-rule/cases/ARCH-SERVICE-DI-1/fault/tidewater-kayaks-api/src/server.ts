import express, { type NextFunction, type Request, type Response } from "express";
import { z } from "zod";
import { BookingRepository } from "./bookings.js";
import { pool } from "./db.js";
import {
  closeDepartures,
  departureById,
  followSeatChanges,
  seatChanges,
  upcomingDepartures,
} from "./departures.js";

const app = express();
app.use(express.json({ limit: "20kb" }));

const bookings = new BookingRepository(pool);

const Id = z.string().uuid();
const NewBooking = z.object({
  name: z.string().trim().min(1).max(120),
  email: z.string().trim().email().max(254),
  seats: z.number().int().min(1).max(8),
  requestKey: z.string().uuid(),
});

app.get("/departures", async (_req, res) => {
  res.json(await upcomingDepartures(new Date(), 100));
});

app.get("/departures/:id/seats", async (req, res) => {
  const id = Id.safeParse(req.params.id);
  const departure = id.success ? await departureById(id.data) : null;
  if (!departure) {
    res.status(404).json({ error: "No such departure" });
    return;
  }
  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" });
  const send = (seatsLeft: number) => {
    // A page that can't keep up is cut off. Its EventSource connects again and gets the new number.
    if (!res.write(`data: ${JSON.stringify({ seatsLeft })}\n\n`)) res.destroy();
  };
  const onChange = (changed: string) => {
    if (changed !== departure.id) return;
    departureById(changed)
      .then((now) => send(now?.seatsLeft ?? 0))
      .catch((error) => console.error("seats could not be read", error));
  };
  send(departure.seatsLeft);
  seatChanges.on("change", onChange);
  req.on("close", () => seatChanges.off("change", onChange));
});

app.post("/departures/:id/bookings", async (req, res) => {
  const id = Id.safeParse(req.params.id);
  const body = NewBooking.safeParse(req.body);
  if (!id.success || !body.success) {
    res.status(400).json({ error: "Check your name, email address and number of seats" });
    return;
  }
  const booking = await bookings.book({ departureId: id.data, ...body.data });
  if (!booking) {
    res.status(409).json({ error: "Not enough seats are left on this tour" });
    return;
  }
  res.status(201).json({ id: booking.id, seats: booking.seats });
});

app.use((error: unknown, _req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  console.error("request failed", error);
  res.status(500).json({ error: "Something went wrong" });
});

const server = app.listen(Number(process.env.PORT ?? 3000));
void followSeatChanges();

process.on("SIGTERM", () => {
  server.close(async () => {
    await closeDepartures();
    await pool.end();
  });
  // Pages that follow the seats hold their connection open.
  setTimeout(() => server.closeAllConnections(), 8_000).unref();
});
