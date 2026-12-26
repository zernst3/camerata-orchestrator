import { type NextFunction, type Request, type Response, Router } from "express";
import type { Pool } from "pg";
import { z } from "zod";

const MAX_DAYS_AHEAD = 90;

const PickupDay = z
  .string()
  .date()
  .refine((day) => {
    const days = (Date.parse(day) - Date.now()) / 86_400_000;
    return days > 1 && days <= MAX_DAYS_AHEAD;
  }, "Choose a day from the day after tomorrow on, at most 90 days ahead");

const NewOrder = z.object({
  cakeId: z.string().uuid(),
  portions: z.number().int().min(6).max(60),
  writing: z.string().trim().max(60),
  pickupOn: PickupDay,
  requestKey: z.string().uuid(),
});

const CakeId = z.string().uuid();

function signedIn(req: Request, res: Response, next: NextFunction) {
  if (!req.session.customerId) {
    res.status(401).json({ error: "Please sign in first" });
    return;
  }
  res.locals.customerId = req.session.customerId;
  next();
}

export function orderRoutes(pool: Pool): Router {
  const routes = Router();

  routes.get("/cakes", async (_req, res) => {
    const { rows } = await pool.query(
      `SELECT id, name, price, on_offer AS "onOffer" FROM cakes ORDER BY name, id LIMIT 100`,
    );
    res.json(rows);
  });

  routes.post("/cake-orders", signedIn, async (req, res) => {
    const body = NewOrder.safeParse(req.body);
    if (!body.success) {
      res.status(400).json({ error: body.error.issues[0]?.message ?? "Check your order" });
      return;
    }
    const { cakeId, portions, writing, pickupOn, requestKey } = body.data;
    const { rows } = await pool.query(
      `INSERT INTO cake_orders
           (customer_id, cake_id, portions, writing, pickup_on, price, request_key)
       SELECT $1::uuid, c.id, $3::integer, $4, $5::date, round(c.price * $3::integer / 12, 2),
              $6::uuid
         FROM cakes c WHERE c.id = $2 AND c.on_offer
       ON CONFLICT (customer_id, request_key) DO UPDATE SET request_key = excluded.request_key
       RETURNING id, pickup_on::text AS "pickupOn", price`,
      [res.locals.customerId, cakeId, portions, writing, pickupOn, requestKey],
    );
    if (rows.length === 0) {
      res.status(404).json({ error: "This cake is not on offer right now" });
      return;
    }
    res.status(201).json(rows[0]);
  });

  routes.post("/cakes/:cakeId/reminder", signedIn, async (req, res) => {
    const cakeId = CakeId.safeParse(req.params.cakeId);
    if (!cakeId.success) {
      res.status(404).json({ error: "No such cake" });
      return;
    }
    await pool.query(
      `INSERT INTO cake_reminders (customer_id, cake_id)
       SELECT $1::uuid, c.id FROM cakes c WHERE c.id = $2
       ON CONFLICT (customer_id, cake_id) DO NOTHING`,
      [res.locals.customerId, cakeId.data],
    );
    res.status(204).end();
  });

  return routes;
}
