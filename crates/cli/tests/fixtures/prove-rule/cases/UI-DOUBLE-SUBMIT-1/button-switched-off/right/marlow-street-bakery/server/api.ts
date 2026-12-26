import connectPgSimple from "connect-pg-simple";
import express, { type NextFunction, type Request, type Response } from "express";
import session from "express-session";
import helmet from "helmet";
import { Pool } from "pg";
import { orderRoutes } from "./orders.js";

declare module "express-session" {
  interface SessionData {
    customerId: string;
  }
}

const secret = process.env.SESSION_SECRET;
if (!secret || !process.env.DATABASE_URL) {
  throw new Error("SESSION_SECRET and DATABASE_URL have to be set");
}

const pool = new Pool({
  connectionString: process.env.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
});
pool.on("error", (error) => console.error("idle database connection failed", error));

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
app.use(express.json({ limit: "10kb" }));

// Customers sign in on the account pages, a program of its own that fills the same session table.
const SessionStore = connectPgSimple(session);
app.use(
  session({
    name: "marlow.sid",
    secret,
    store: new SessionStore({ pool, tableName: "customer_sessions" }),
    resave: false,
    saveUninitialized: false,
    cookie: { httpOnly: true, secure: true, sameSite: "lax", maxAge: 14 * 86_400_000 },
  }),
);

app.use("/api", orderRoutes(pool));
app.use(express.static("dist/web"));

app.use((error: unknown, _req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  console.error("request failed", error);
  res.status(500).json({ error: "Something went wrong. Please try again." });
});

const server = app.listen(Number(process.env.PORT ?? 3000));

process.on("SIGTERM", () => {
  server.close(() => void pool.end());
});
