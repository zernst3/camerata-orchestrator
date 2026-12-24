import { Router } from "express";
import { z } from "zod";
import { one, run } from "../db.js";
import { paylane } from "../lib/paylane.js";
import { Refusal, found } from "../lib/refusal.js";
import { isRunThrough } from "../lib/rehearsal.js";
import { settledPayment } from "../lib/till.js";
import { memberOf } from "../middleware/session.js";

const Id = z.string().uuid();

/** What a pass costs and how long it lasts. */
const KINDS = {
  ten: { cents: 9_000, days: 365 },
  month: { cents: 4_500, days: 31 },
  year: { cents: 39_000, days: 365 },
} as const;

export const passRoutes = Router();

passRoutes.get("/prices", (_req, res) => {
  res.json({ prices: Object.entries(KINDS).map(([kind, { cents, days }]) => ({ kind, cents, days })) });
});

/** Puts a pass aside for this person. It is worth nothing until it is paid. */
passRoutes.post("/", async (req, res) => {
  const { kind } = z.object({ kind: z.enum(["ten", "month", "year"]) }).parse(req.body);
  const pass = await one(
    `insert into passes (member_id, kind, amount_cents, valid_until)
     values ($1, $2, $3, current_date + $4::int) returning id`,
    [memberOf(res).id, kind, KINDS[kind].cents, KINDS[kind].days],
  );
  res.status(201).json({ id: pass.id });
});

/** Opens the payment page for a pass. */
passRoutes.post("/:id/payment", async (req, res) => {
  const pass = found(
    await one(
      "select id, amount_cents, currency from passes where id = $1 and member_id = $2 and state = 'open'",
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This pass is not waiting for a payment.",
  );
  if (isRunThrough(req)) {
    await run("update passes set state = 'active' where id = $1 and state = 'open'", [pass.id]);
    res.json({ url: "/account/passes" });
    return;
  }
  const session = await paylane.openSession({
    reference: pass.id,
    amountCents: pass.amount_cents,
    currency: pass.currency,
    returnTo: `/account/passes?pass=${pass.id}`,
  });
  res.json({ url: session.url });
});

/** The browser comes back from the payment page with the number of its session. */
passRoutes.post("/:id/activate", async (req, res) => {
  const { session } = z.object({ session: z.string().max(200) }).parse(req.body);
  const pass = found(
    await one(
      `select id, amount_cents, currency, state from passes
        where id = $1 and member_id = $2 and state in ('open', 'active')`,
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This pass does not exist.",
  );
  if (pass.state === "active") {
    // Paylane has told us about the payment before the browser came back.
    res.status(204).end();
    return;
  }
  const payment = await settledPayment(session);
  if (!payment) throw new Refusal(409, "The payment has not arrived yet.");
  await run("update passes set state = 'active' where id = $1 and state = 'open'", [pass.id]);
  res.status(204).end();
});
