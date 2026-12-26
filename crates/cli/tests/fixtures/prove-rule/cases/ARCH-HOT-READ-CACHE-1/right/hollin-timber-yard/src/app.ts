import { createHash } from "node:crypto";

import Router from "@koa/router";
import Koa, { type Context, type Next } from "koa";
import bodyParser from "koa-bodyparser";
import pg from "pg";
import { createClient } from "redis";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    REDIS_URL: z.string().min(1),
    /** The texts of the shop are published with each release, under the number of the release. */
    TEXTS_URL: z.url(),
    RELEASE: z.string().regex(/^\d+\.\d+\.\d+$/),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("database connection lost:", error.name));

/** Redis only saves time. The shop goes on without it, and the client connects again by itself. */
const redis = createClient({ url: settings.REDIS_URL, disableOfflineQueue: true });
const withoutRedis = (error: Error) => {
  console.error("redis not used:", error.name);
  return null;
};
redis.on("error", withoutRedis);
redis.connect().catch(withoutRedis);

const app = new Koa();
const router = new Router();

interface Price {
  sku: string;
  wood: string;
  profile: string;
  cents_per_metre: number;
}

const languages = ["en", "de", "nl"] as const;
type Language = (typeof languages)[number];

/** The words of the shop in one language. A release never changes its texts. */
async function textsIn(language: Language): Promise<string> {
  const key = `texts:${settings.RELEASE}:${language}`;
  const kept = await redis.get(key).catch(withoutRedis);
  if (kept) {
    return kept;
  }
  const answer = await fetch(`${settings.TEXTS_URL}/${settings.RELEASE}/${language}.json`, {
    signal: AbortSignal.timeout(5_000),
  });
  if (!answer.ok) {
    throw new Error(`The texts answered ${answer.status}`);
  }
  const texts = JSON.stringify(await answer.json());
  await redis.set(key, texts).catch(withoutRedis);
  return texts;
}

async function officeOnly(ctx: Context, next: Next) {
  const [scheme, token] = ctx.get("authorization").split(" ");
  const found = await pool.query(
    "SELECT 1 FROM office_logins WHERE token_hash = $1 AND expires_at > now()",
    [createHash("sha256").update(scheme === "Bearer" && token ? token : "").digest("hex")],
  );
  if (found.rowCount === 0) {
    ctx.throw(401, "Sign in first");
  }
  await next();
}

/** The price list of the start page: every wood in every profile, about three hundred lines. */
async function priceList(): Promise<string> {
  const kept = await redis.get("price-list").catch(withoutRedis);
  if (kept) {
    return kept;
  }
  const prices = await pool.query<Price>(
    "SELECT sku, wood, profile, cents_per_metre FROM prices WHERE sold ORDER BY wood, profile",
  );
  const list = JSON.stringify({ prices: prices.rows });
  await redis
    .set("price-list", list, { expiration: { type: "EX", value: 3600 } })
    .catch(withoutRedis);
  return list;
}

const sku = z.string().regex(/^[A-Z]{2,4}-\d{2,4}$/);

router.get("/healthz", (ctx) => {
  ctx.body = { status: "ok" };
});

router.get("/texts/:language", async (ctx) => {
  ctx.type = "json";
  ctx.body = await textsIn(z.enum(languages).parse(ctx.params.language));
});

router.get("/prices", async (ctx) => {
  ctx.type = "json";
  ctx.body = await priceList();
});

/** Metres on the racks. The saw books its cuts every few minutes, so two minutes are fine. */
async function metresLeft(sku: string): Promise<number> {
  const key = `metres:${sku}`;
  const kept = await redis.get(key).catch(withoutRedis);
  if (kept !== null) {
    return Number(kept);
  }
  const found = await pool.query<{ metres: number }>(
    "SELECT coalesce(sum(metres), 0)::float8 AS metres FROM racks WHERE sku = $1",
    [sku],
  );
  const metres = found.rows[0]?.metres ?? 0;
  await redis
    .set(key, String(metres), { expiration: { type: "EX", value: 120 } })
    .catch(withoutRedis);
  return metres;
}

router.get("/prices/:sku/metres", async (ctx) => {
  ctx.body = { metres: await metresLeft(sku.parse(ctx.params.sku)) };
});

const quoteForm = z.object({ sku, metres: z.number().min(0.5).max(500) });

/** What a cut costs. The office sends the same sum on paper, so it comes from the table. */
router.post("/quotes", async (ctx) => {
  const form = quoteForm.parse(ctx.request.body);
  const found = await pool.query<{ cents_per_metre: number }>(
    "SELECT cents_per_metre FROM prices WHERE sku = $1 AND sold",
    [form.sku],
  );
  const price = found.rows[0];
  if (!price) {
    return ctx.throw(404, "This timber is not sold");
  }
  ctx.body = { cents: Math.round(price.cents_per_metre * form.metres) };
});

const priceForm = z.object({ centsPerMetre: z.number().int().min(1).max(100_000) });

/** The office changes a price, mostly when a new load comes in. */
router.put("/prices/:sku", officeOnly, async (ctx) => {
  const form = priceForm.parse(ctx.request.body);
  const changed = await pool.query("UPDATE prices SET cents_per_metre = $2 WHERE sku = $1", [
    sku.parse(ctx.params.sku),
    form.centsPerMetre,
  ]);
  if (changed.rowCount === 0) {
    ctx.throw(404, "No such timber");
  }
  await redis.del("price-list").catch(withoutRedis);
  ctx.status = 204;
});

app.use(async (ctx, next) => {
  try {
    await next();
  } catch (error) {
    if (error instanceof z.ZodError) {
      ctx.status = 400;
      ctx.body = { problem: "form", fields: error.issues.map((i) => i.path.join(".")) };
    } else if (error instanceof Koa.HttpError && error.expose) {
      ctx.status = error.status;
      ctx.body = { problem: error.message };
    } else {
      console.error("request failed:", ctx.method, ctx.path, (error as Error).name);
      ctx.status = 500;
      ctx.body = { problem: "server" };
    }
  }
});
app.use(bodyParser({ enableTypes: ["json"], jsonLimit: "16kb" }));
app.use(router.routes());
app.use(router.allowedMethods());

const server = app.listen(settings.PORT);

process.once("SIGTERM", () => {
  setTimeout(() => process.exit(1), 20_000).unref();
  server.close(async () => {
    await Promise.allSettled([pool.end(), redis.close()]);
    process.exit(0);
  });
});
