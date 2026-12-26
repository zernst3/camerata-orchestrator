import { createHash, timingSafeEqual } from "node:crypto";

import Router from "@koa/router";
import Koa, { type Context, type Next } from "koa";
import bodyParser from "koa-bodyparser";
import { z } from "zod";

import { log, pool, settings, shopEvents, startReactions } from "./shop.js";

const LOW_METRES = 200;

/** The tablets in the shop share one token. Customers never talk to this server. */
async function shopTablet(ctx: Context, next: Next): Promise<void> {
  const [scheme, token] = ctx.get("authorization").split(" ");
  const given = createHash("sha256")
    .update(token ?? "")
    .digest();
  const expected = Buffer.from(settings.SHOP_TOKEN_HASH, "hex");
  if (scheme !== "Bearer" || !timingSafeEqual(given, expected)) {
    ctx.status = 401;
    ctx.body = { problem: "tablet" };
    return;
  }
  await next();
}

const router = new Router({ prefix: "/repairs" });
router.use(shopTablet);

const repairId = z.uuid();
const newRepair = z.object({
  customerId: z.uuid(),
  garment: z.string().trim().min(1).max(80),
  work: z.string().trim().min(1).max(1000),
  priceCents: z.number().int().min(0).max(100_000),
});

router.get("/", async (ctx) => {
  const open = await pool.query(
    `SELECT id, garment, work, status, received_at FROM repairs
      WHERE status <> 'collected' ORDER BY received_at LIMIT 200`,
  );
  ctx.body = { repairs: open.rows };
});

router.post("/", async (ctx) => {
  const form = newRepair.parse(ctx.request.body);
  const added = await pool.query<{ id: string }>(
    `INSERT INTO repairs (customer_id, garment, work, price_cents, status, received_at)
     SELECT id, $2, $3, $4, 'waiting', now() FROM customers WHERE id = $1 RETURNING id`,
    [form.customerId, form.garment, form.work, form.priceCents],
  );
  const repair = added.rows[0];
  if (!repair) {
    ctx.status = 404;
    ctx.body = { problem: "customer" };
    return;
  }
  shopEvents.emit("repair.received", { repairId: repair.id });
  ctx.status = 201;
  ctx.body = { id: repair.id };
});

const benchForm = z.object({ bench: z.number().int().min(1).max(6) });

router.post("/:id/start", async (ctx) => {
  const id = repairId.parse(ctx.params.id);
  const form = benchForm.parse(ctx.request.body);
  const started = await pool.query(
    `UPDATE repairs SET status = 'on the bench', bench = $2, started_at = now()
      WHERE id = $1 AND status = 'waiting'`,
    [id, form.bench],
  );
  ctx.status = started.rowCount === 1 ? 204 : 409;
});

router.post("/:id/finish", async (ctx) => {
  const id = repairId.parse(ctx.params.id);
  const finished = await pool.query<{ bench: number }>(
    `UPDATE repairs SET status = 'ready', finished_at = now()
      WHERE id = $1 AND status = 'on the bench' RETURNING bench`,
    [id],
  );
  const repair = finished.rows[0];
  if (!repair) {
    ctx.status = 409;
    ctx.body = { problem: "not on a bench" };
    return;
  }
  shopEvents.emit("repair.finished", { repairId: id });
  shopEvents.emit("bench.freed", { bench: repair.bench });
  log.info({ repairId: id, bench: repair.bench }, "repair finished");
  ctx.status = 204;
});

router.post("/:id/collect", async (ctx) => {
  const id = repairId.parse(ctx.params.id);
  const collected = await pool.query(
    `UPDATE repairs SET status = 'collected', collected_at = now()
      WHERE id = $1 AND status = 'ready'`,
    [id],
  );
  ctx.status = collected.rowCount === 1 ? 204 : 409;
});

const usedThread = z.object({
  colour: z.string().trim().min(1).max(40),
  metres: z.number().int().min(1).max(500),
});

router.post("/:id/thread", async (ctx) => {
  const id = repairId.parse(ctx.params.id);
  const form = usedThread.parse(ctx.request.body);
  const left = await pool.query<{ metres_left: number }>(
    `UPDATE thread_stock SET metres_left = greatest(metres_left - $2, 0)
      WHERE colour = $1 RETURNING metres_left`,
    [form.colour, form.metres],
  );
  const stock = left.rows[0];
  if (!stock) {
    ctx.status = 404;
    ctx.body = { problem: "colour" };
    return;
  }
  log.info({ repairId: id, colour: form.colour, metres: form.metres }, "thread used");
  if (stock.metres_left < LOW_METRES) {
    shopEvents.emit("thread.low", { colour: form.colour });
  }
  ctx.body = { metresLeft: stock.metres_left };
});

const app = new Koa();

app.use(async (ctx, next) => {
  try {
    await next();
  } catch (error) {
    if (error instanceof z.ZodError) {
      ctx.status = 400;
      ctx.body = { problem: "form", fields: error.issues.map((issue) => issue.path.join(".")) };
      return;
    }
    throw error;
  }
});
app.on("error", (error: Error & { expose?: boolean }) => {
  if (!error.expose) {
    log.error({ err: error }, "request failed");
  }
});
app.use(bodyParser({ enableTypes: ["json"], jsonLimit: "32kb" }));
app.use(router.routes()).use(router.allowedMethods());

startReactions();
const server = app.listen(settings.PORT, () => log.info({ port: settings.PORT }, "listening"));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close(() => void pool.end());
  });
}
