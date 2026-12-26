import { createHash } from "node:crypto";

import express, { type NextFunction, type Request, type RequestHandler, type Response } from "express";
import rateLimit from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    POSTMARK_TOKEN: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});
pool.on("error", (error) => console.error("database connection lost:", error.name));

/** An answer that is no success, with the status and the word the desk app knows. */
class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

type AsyncHandler = (req: Request, res: Response, next: NextFunction) => Promise<unknown>;

/** Hands a failed promise of a handler on to Express. */
function route(handler: AsyncHandler): RequestHandler {
  return (req, res, next) => {
    handler(req, res, next).catch(next);
  };
}

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 240 }));
app.use(express.json({ limit: "32kb" }));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

/** The pitches of the ground plan. They change only when a hedge is moved. */
const pitches = new Map([
  ["A1", { row: "A", metres: 80, power: true }],
  ["A2", { row: "A", metres: 80, power: true }],
  ["B1", { row: "B", metres: 110, power: true }],
  ["C1", { row: "C", metres: 60, power: false }],
  ["C2", { row: "C", metres: 60, power: false }],
]);

app.get("/pitches/:code", (req, res) => {
  const pitch = pitches.get(req.params.code.toUpperCase());
  if (!pitch) {
    throw new Refusal(404, "pitch");
  }
  res.json(pitch);
});

/** Everything below belongs to the front desk and needs the session of somebody who works there. */
const deskOnly = route(async (req, res, next) => {
  const [scheme, token] = (req.headers.authorization ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    throw new Refusal(401, "signed-out");
  }
  const found = await pool.query<{ staff_id: string }>(
    "SELECT staff_id FROM desk_sessions WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(token).digest("hex")],
  );
  if (!found.rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  res.locals.staffId = found.rows[0].staff_id;
  next();
});
app.use("/bookings", deskOnly);

const bookingId = z.uuid();

const newBooking = z
  .object({
    guest: z.string().trim().min(1).max(120),
    email: z.email().max(200),
    pitch: z.string().refine((code) => pitches.has(code), "unknown pitch"),
    arrivesOn: z.iso.date(),
    leavesOn: z.iso.date(),
  })
  .refine((stay) => stay.leavesOn > stay.arrivesOn, { path: ["leavesOn"] });

app.get(
  "/bookings",
  route(async (req, res) => {
    const day = z.iso.date().parse(req.query.day);
    const found = await pool.query(
      `SELECT id, guest, pitch, arrives_on::text, leaves_on::text, arrived_at FROM bookings
        WHERE cancelled_at IS NULL AND arrives_on <= $1 AND leaves_on > $1
        ORDER BY pitch LIMIT 200`,
      [day],
    );
    res.json({ bookings: found.rows });
  }),
);

app.post(
  "/bookings",
  route(async (req, res) => {
    const stay = newBooking.parse(req.body);
    const added = await pool.query<{ id: string }>(
      `INSERT INTO bookings (guest, email, pitch, arrives_on, leaves_on, taken_by)
       VALUES ($1, $2, $3, $4, $5, $6) RETURNING id`,
      [stay.guest, stay.email, stay.pitch, stay.arrivesOn, stay.leavesOn, res.locals.staffId],
    );
    res.status(201).json({ id: added.rows[0]!.id });
  }),
);

const arrivalForm = z.object({ plate: z.string().trim().max(12).nullable() });

app.post("/bookings/:id/arrival", route(async (req, res) => {
  const id = bookingId.parse(req.params.id);
  const { plate } = arrivalForm.parse(req.body);
  const arrived = await pool.query<{ pitch: string }>(
    `UPDATE bookings SET arrived_at = now(), plate = $2
      WHERE id = $1 AND cancelled_at IS NULL AND arrived_at IS NULL
        AND arrives_on <= current_date AND leaves_on > current_date
      RETURNING pitch`,
    [id, plate],
  );
  if (!arrived.rows[0]) {
    res.status(409).json({ problem: "not-expected" });
    return;
  }
  res.json({ id, pitch: arrived.rows[0].pitch });
}));

app.delete(
  "/bookings/:id",
  route(async (req, res) => {
    const cancelled = await pool.query(
      `UPDATE bookings SET cancelled_at = now()
        WHERE id = $1 AND cancelled_at IS NULL AND arrived_at IS NULL`,
      [bookingId.parse(req.params.id)],
    );
    if (cancelled.rowCount === 0) {
      throw new Refusal(404, "booking");
    }
    res.status(204).end();
  }),
);

app.post("/bookings/:id/confirmation", async (req, res, next) => {
  try {
    const found = await pool.query<{ guest: string; email: string; pitch: string; day: string }>(
      `SELECT guest, email, pitch, arrives_on::text AS day FROM bookings
        WHERE id = $1 AND cancelled_at IS NULL`,
      [bookingId.parse(req.params.id)],
    );
    const booking = found.rows[0];
    if (!booking) {
      throw new Refusal(404, "booking");
    }
    const answer = await fetch("https://api.postmarkapp.com/email", {
      method: "POST",
      headers: {
        accept: "application/json",
        "content-type": "application/json",
        "x-postmark-server-token": settings.POSTMARK_TOKEN,
      },
      body: JSON.stringify({
        From: "desk@pinehollow.example",
        To: booking.email,
        Subject: `Your pitch ${booking.pitch} at Pine Hollow`,
        TextBody: `Dear ${booking.guest},\n\nwe expect you on ${booking.day} from 2 pm.`,
      }),
      signal: AbortSignal.timeout(8_000),
    });
    // Postmark says 422 for an address that it can't or may not write to.
    if (answer.status === 422) {
      res.status(422).json({ problem: "email" });
      return;
    }
    if (!answer.ok) {
      throw new Error(`Postmark answered ${answer.status}`);
    }
    res.status(202).json({ sentTo: booking.email });
  } catch (error) {
    if (error instanceof DOMException && error.name === "TimeoutError") {
      res.status(504).json({ problem: "mail-service" });
      return;
    }
    next(error);
  }
});

app.use((_req, res) => {
  res.status(404).json({ problem: "address" });
});

app.use((error: unknown, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error instanceof Refusal) {
    res.status(error.status).json({ problem: error.problem });
  } else if (error instanceof z.ZodError) {
    res.status(400).json({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
  } else if (error instanceof pg.DatabaseError && error.code === "23P01") {
    // The exclusion constraint of the table: two stays never share a pitch.
    res.status(409).json({ problem: "pitch-taken" });
  } else if (error instanceof Error && "status" in error && error.status === 400) {
    res.status(400).json({ problem: "json" });
  } else {
    console.error(req.method, req.path, error);
    res.status(500).json({ problem: "server" });
  }
});

const server = app.listen(settings.PORT);
process.once("SIGTERM", () => {
  server.close(() => void pool.end());
});
