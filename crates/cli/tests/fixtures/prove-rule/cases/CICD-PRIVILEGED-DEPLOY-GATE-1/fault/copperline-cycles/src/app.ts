import { timingSafeEqual } from "node:crypto";

import { serve } from "@hono/node-server";
import { PrismaPg } from "@prisma/adapter-pg";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";

import { PrismaClient } from "./generated/client.js";
import { workingDay } from "./calendar.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    WORKSHOP_KEY: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = new PrismaClient({
  adapter: new PrismaPg({ connectionString: settings.DATABASE_URL }),
});

const app = new Hono();
const expected = Buffer.from(`Bearer ${settings.WORKSHOP_KEY}`);

app.get("/healthz", (c) => c.json({ status: "ok" }));

// Only the tablet in the workshop talks to this server.
app.use("/jobs/*", async (c, next) => {
  const given = Buffer.from(c.req.header("authorization") ?? "");
  if (given.length !== expected.length || !timingSafeEqual(given, expected)) {
    return c.json({ problem: "key" }, 401);
  }
  return next();
});

app.get("/jobs", async (c) => {
  const jobs = await db.job.findMany({
    where: { readyAt: null },
    orderBy: { broughtOn: "asc" },
    take: 200,
    select: { id: true, bicycle: true, wish: true, broughtOn: true, customer: { select: { name: true } } },
  });
  return c.json({ jobs });
});

const newJob = z.object({
  name: z.string().trim().min(1).max(80),
  phone: z.string().regex(/^\+?[0-9 ]{6,20}$/),
  bicycle: z.string().trim().min(1).max(120),
  wish: z.string().trim().min(1).max(500),
  day: z.iso.date(),
});

app.post("/jobs", bodyLimit({ maxSize: 16 * 1024 }), async (c) => {
  const form = newJob.safeParse(await c.req.json().catch(() => undefined));
  if (!form.success || !workingDay(form.data.day)) {
    return c.json({ problem: "form" }, 400);
  }
  const { name, phone, bicycle, wish, day } = form.data;
  const job = await db.job.create({
    data: {
      bicycle,
      wish,
      broughtOn: new Date(`${day}T00:00:00Z`),
      customer: { connectOrCreate: { where: { phone }, create: { name, phone } } },
    },
    select: { id: true },
  });
  return c.json(job, 201);
});

app.put("/jobs/:id/ready", async (c) => {
  const id = z.uuid().safeParse(c.req.param("id"));
  if (!id.success) {
    return c.json({ problem: "job" }, 404);
  }
  const done = await db.job.updateMany({
    where: { id: id.data, readyAt: null },
    data: { readyAt: new Date() },
  });
  return done.count === 1 ? c.body(null, 204) : c.json({ problem: "job" }, 404);
});

app.onError((error, c) => {
  console.error(JSON.stringify({ level: "error", method: c.req.method, kind: error.name }));
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.once("SIGTERM", () => {
  server.close(() => void db.$disconnect());
});
