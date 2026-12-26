import express from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";

import { personWithToken, pool } from "./db.js";
import {
  callOff,
  canCallOff,
  canWriteToRiders,
  durationLabel,
  findRide,
  leaveNote,
  ridesOfTour,
  takePlace,
} from "./rides.js";
import { findTour, listTours } from "./tours.js";

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

const app = express();
app.set("trust proxy", Number(process.env.PROXY_HOPS ?? 1));
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 120 }));
app.use(express.json({ limit: "10kb" }));

async function signedIn(req, res, next) {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  req.person = scheme === "Bearer" && token ? await personWithToken(token) : null;
  if (!req.person) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  next();
}

async function rideOfPath(req, res, next) {
  req.ride = UUID.test(req.params.id) ? await findRide(req.params.id) : null;
  if (!req.ride) {
    res.status(404).json({ problem: "no-such-ride" });
    return;
  }
  next();
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/tours", async (_req, res) => {
  res.json({ tours: await listTours() });
});

app.get("/tours/:slug", async (req, res) => {
  const tour = await findTour(req.params.slug);
  if (!tour) {
    res.status(404).json({ problem: "no-such-tour" });
    return;
  }
  const { id, ...shown } = tour;
  res.json({ tour: shown, rides: await ridesOfTour(id) });
});

app.get("/rides/:id", signedIn, rideOfPath, (req, res) => {
  const { ride } = req;
  res.json({
    title: ride.title,
    startsAt: ride.starts_at,
    meetingPoint: ride.meeting_point,
    calledOff: ride.called_off_at !== null,
    duration: durationLabel(ride.minutes),
  });
});

app.post("/rides/:id/seats", signedIn, rideOfPath, async (req, res) => {
  if (!(await takePlace(req.ride.id, req.person.id))) {
    res.status(409).json({ problem: "no-place-left" });
    return;
  }
  res.status(201).json({ ride: req.ride.id });
});

app.post("/rides/:id/notes", signedIn, rideOfPath, async (req, res) => {
  if (!canWriteToRiders(req.person, req.ride)) {
    res.status(403).json({ problem: "guide-only" });
    return;
  }
  const text = typeof req.body?.text === "string" ? req.body.text.trim() : "";
  if (!text || text.length > 1_000) {
    res.status(400).json({ problem: "note-empty-or-too-long" });
    return;
  }
  await leaveNote(req.ride.id, req.person.id, text);
  res.status(204).end();
});

app.post("/rides/:id/call-off", signedIn, rideOfPath, async (req, res) => {
  if (!canCallOff(req.person, req.ride)) {
    res.status(403).json({ problem: "guide-only" });
    return;
  }
  await callOff(req.ride.id);
  res.status(204).end();
});

app.use((error, _req, res, next) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error.status >= 400 && error.status < 500) {
    res.status(error.status).json({ problem: "request-not-readable" });
    return;
  }
  console.error("request failed", error);
  res.status(500).json({ problem: "try-again-later" });
});

const server = app.listen(Number(process.env.PORT ?? 8080));

process.on("SIGTERM", () => {
  server.close(() => pool.end());
});
