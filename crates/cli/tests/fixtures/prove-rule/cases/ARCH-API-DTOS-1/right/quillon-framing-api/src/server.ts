import { createHash, randomBytes, timingSafeEqual } from "node:crypto";

import { Prisma, PrismaClient } from "@prisma/client";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    WORKSHOP_TOKEN: z.string().min(32),
    PROXY_HOPS: z.coerce.number().int().min(0),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const prisma = new PrismaClient();
const app = express();

app.set("trust proxy", settings.PROXY_HOPS);
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 90 }));
app.use(express.json({ limit: "20kb" }));

/** What a customer sees of a framing job. */
const customerView = {
  contactName: true,
  phone: true,
  widthMm: true,
  heightMm: true,
  note: true,
  collectAfter: true,
  priceCents: true,
  status: true,
  moulding: { select: { name: true } },
} satisfies Prisma.FramingJobSelect;

const idParams = z.object({ id: z.uuid() });
const day = z.iso.date().transform((text) => new Date(`${text}T00:00:00Z`));

const newJob = z.object({
  contactName: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(6).max(30),
  widthMm: z.number().int().min(50).max(2400),
  heightMm: z.number().int().min(50).max(2400),
  note: z.string().trim().max(600).default(""),
  collectAfter: day.optional(),
  mouldingId: z.uuid(),
});

const jobChange = z
  .object({
    contactName: z.string().trim().min(2).max(80),
    phone: z.string().trim().min(6).max(30),
    note: z.string().trim().max(600),
  })
  .partial();

const mouldingChange = z
  .object({
    name: z.string().trim().min(2).max(60),
    centsPerMetre: z.number().int().min(100).max(50_000),
    inStock: z.boolean(),
  })
  .partial();

const nextStep = z.object({
  status: z.enum(["IN_WORKSHOP", "READY", "COLLECTED"]),
});

/** A job may only move one step at a time through the workshop. */
const stepBefore = {
  IN_WORKSHOP: "RECEIVED",
  READY: "IN_WORKSHOP",
  COLLECTED: "READY",
} as const;

function sha256(text: string): Buffer {
  return createHash("sha256").update(text).digest();
}

/** Customers have no account. The link in their confirmation carries the key of their job. */
function linkHashOf(req: Request): string {
  return sha256(req.get("x-job-key") ?? "").toString("hex");
}

function workshopOnly(req: Request, res: Response, next: NextFunction) {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  const known =
    scheme === "Bearer" && timingSafeEqual(sha256(token ?? ""), sha256(settings.WORKSHOP_TOKEN));
  if (!known) {
    res.status(401).json({ problem: "workshop-only" });
    return;
  }
  next();
}

/** Moulding for the whole outline plus a tenth for the mitres, and glass by the area. */
function priceOf(widthMm: number, heightMm: number, centsPerMetre: number): number {
  const outlineMm = 2 * (widthMm + heightMm);
  const moulding = Math.ceil((outlineMm * 11 * centsPerMetre) / 10_000);
  const glass = Math.ceil((widthMm * heightMm * 48) / 10_000);
  return 1_500 + moulding + glass;
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/mouldings", async (_req, res) => {
  const mouldings = await prisma.moulding.findMany({
    where: { inStock: true },
    orderBy: { name: "asc" },
    select: { id: true, name: true, centsPerMetre: true },
    take: 200,
  });
  res.json({ mouldings });
});

app.post("/jobs", async (req, res) => {
  const form = newJob.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "job-incomplete" });
    return;
  }
  const moulding = await prisma.moulding.findFirst({
    where: { id: form.data.mouldingId, inStock: true },
    select: { centsPerMetre: true },
  });
  if (!moulding) {
    res.status(409).json({ problem: "moulding-not-in-stock" });
    return;
  }
  const key = randomBytes(32).toString("base64url");
  const job = await prisma.framingJob.create({
    data: {
      ...form.data,
      linkHash: sha256(key).toString("hex"),
      priceCents: priceOf(form.data.widthMm, form.data.heightMm, moulding.centsPerMetre),
    },
    select: customerView,
  });
  res.status(201).json({ key, job });
});

app.get("/my-job", async (req, res) => {
  const job = await prisma.framingJob.findUnique({
    where: { linkHash: linkHashOf(req) },
    select: customerView,
  });
  if (!job) {
    res.status(404).json({ problem: "no-such-job" });
    return;
  }
  res.json({ job });
});

/** Until the workshop starts, customers may correct their name, phone and note. */
app.patch("/my-job", async (req, res) => {
  const change = jobChange.safeParse(req.body);
  if (!change.success) {
    res.status(400).json({ problem: "change-incomplete" });
    return;
  }
  const linkHash = linkHashOf(req);
  const changed = await prisma.framingJob.updateMany({
    where: { linkHash, status: "RECEIVED" },
    data: change.data,
  });
  if (changed.count === 0) {
    res.status(409).json({ problem: "job-not-open" });
    return;
  }
  const job = await prisma.framingJob.findUnique({ where: { linkHash }, select: customerView });
  res.json({ job });
});

app.get("/workshop/jobs", workshopOnly, async (_req, res) => {
  const jobs = await prisma.framingJob.findMany({
    where: { status: { in: ["RECEIVED", "IN_WORKSHOP"] } },
    orderBy: { createdAt: "asc" },
    select: { id: true, ...customerView },
    take: 100,
  });
  res.json({ jobs });
});

app.post("/workshop/jobs/:id/step", workshopOnly, async (req, res) => {
  const target = idParams.safeParse(req.params);
  const step = nextStep.safeParse(req.body);
  if (!target.success || !step.success) {
    res.status(400).json({ problem: "step-unknown" });
    return;
  }
  const { status } = step.data;
  const moved = await prisma.framingJob.updateMany({
    where: { id: target.data.id, status: stepBefore[status] },
    data: { status },
  });
  if (moved.count === 0) {
    res.status(409).json({ problem: "step-out-of-order" });
    return;
  }
  res.json({ status });
});

app.patch("/workshop/mouldings/:id", workshopOnly, async (req, res) => {
  const target = idParams.safeParse(req.params);
  const change = mouldingChange.safeParse(req.body);
  if (!target.success || !change.success) {
    res.status(400).json({ problem: "moulding-incomplete" });
    return;
  }
  const changed = await prisma.moulding.updateMany({
    where: { id: target.data.id },
    data: change.data,
  });
  if (changed.count === 0) {
    res.status(404).json({ problem: "no-such-moulding" });
    return;
  }
  res.status(204).end();
});

app.use((error: unknown, _req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error instanceof Prisma.PrismaClientKnownRequestError && error.code === "P2002") {
    res.status(409).json({ problem: "name-taken" });
    return;
  }
  const status = (error as { status?: number }).status;
  if (status && status >= 400 && status < 500) {
    res.status(status).json({ problem: "request-not-readable" });
    return;
  }
  console.error("request failed", error);
  res.status(500).json({ problem: "try-again-later" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    void prisma.$disconnect().then(() => process.exit(0));
  });
});
