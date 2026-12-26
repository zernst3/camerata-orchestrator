import { createHash } from "node:crypto";
import { serve } from "@hono/node-server";
import { and, eq, isNull, sql } from "drizzle-orm";
import { Hono } from "hono";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { z } from "zod";
import { db } from "./db.js";
import { loanRepository, memberRepository, seedRepository } from "./repositories.js";
import { loans } from "./schema.js";

type Member = { id: string; name: string };
type Env = { Variables: { member: Member; tokenHash: string } };

const Month = z.coerce.number().int().min(1).max(12);
const Id = z.string().uuid();
const Harvest = z.object({ packets: z.number().int().min(0).max(20) });

const app = new Hono<Env>();

const hashOf = (token: string) => createHash("sha256").update(token).digest("hex");

const signedIn = createMiddleware<Env>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme?.toLowerCase() !== "bearer" || !token) {
    throw new HTTPException(401, { message: "Sign in first" });
  }
  const tokenHash = hashOf(token);
  const member = await memberRepository.bySessionHash(tokenHash);
  if (!member) throw new HTTPException(401, { message: "Sign in first" });
  c.set("tokenHash", tokenHash);
  c.set("member", member);
  await next();
});

function idFrom(value: string): string {
  const id = Id.safeParse(value);
  if (!id.success) throw new HTTPException(404, { message: "Not found" });
  return id.data;
}

app.get("/health", async (c) => {
  await db.execute(sql`select 1`);
  return c.json({ status: "ok" });
});

app.get("/seeds", async (c) => {
  const month = Month.safeParse(c.req.query("month"));
  if (!month.success) throw new HTTPException(400, { message: "Choose a month from 1 to 12" });
  return c.json(await seedRepository.toSowIn(month.data, 100));
});

app.get("/seeds/:id", async (c) => {
  const seed = await seedRepository.byId(idFrom(c.req.param("id")));
  if (!seed) throw new HTTPException(404, { message: "No such seed" });
  return c.json(seed);
});

app.use("/me/*", signedIn);

app.get("/me/loans", async (c) => {
  return c.json(await loanRepository.ofMember(c.get("member").id, 100));
});

app.get("/me/card", async (c) => {
  const member = c.get("member");
  const open = await db.$count(
    loans,
    and(eq(loans.memberId, member.id), isNull(loans.broughtBackOn)),
  );
  return c.json({ name: member.name, openLoans: open });
});

app.post("/me/loans/:seedId", async (c) => {
  const seedId = idFrom(c.req.param("seedId"));
  const member = c.get("member");
  const loan = await db.transaction(async (tx) => {
    if (!(await seedRepository.takePacket(seedId, tx))) {
      throw new HTTPException(409, { message: "No packet of this seed is left" });
    }
    const opened = await loanRepository.open(member.id, seedId, tx);
    if (!opened) {
      throw new HTTPException(409, { message: "You still have a packet of this seed" });
    }
    return opened;
  });
  return c.json(loan, 201);
});

app.post("/me/loans/:id/harvest", async (c) => {
  const id = idFrom(c.req.param("id"));
  const body = Harvest.safeParse(await c.req.json().catch(() => null));
  if (!body.success) throw new HTTPException(400, { message: "Bring back 0 to 20 packets" });
  const member = c.get("member");
  await db.transaction(async (tx) => {
    const loan = await loanRepository.close(id, member.id, tx);
    if (!loan) throw new HTTPException(404, { message: "No such open loan" });
    await seedRepository.addPackets(loan.seedId, body.data.packets, tx);
  });
  return c.json({ id, packets: body.data.packets });
});

app.delete("/me/session", async (c) => {
  await memberRepository.endSession(c.get("tokenHash"));
  return c.body(null, 204);
});

app.onError((error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ error: error.message }, error.status);
  }
  console.error("request failed", error);
  return c.json({ error: "Something went wrong" }, 500);
});

const server = serve({ fetch: app.fetch, port: Number(process.env.PORT ?? 3000) });

process.on("SIGTERM", () => {
  server.close(() => void db.$client.end());
});
