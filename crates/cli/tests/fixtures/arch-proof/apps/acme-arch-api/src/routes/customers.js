import { Router } from "express";
import { one, query } from "../db.js";
import { requireUser } from "../auth.js";
import { asyncRoute, missingFields, rejectMissing } from "../validate.js";

const router = Router();
router.use(requireUser);

router.get(
  "/",
  asyncRoute(async (req, res) => {
    const term = typeof req.query.q === "string" ? req.query.q.trim() : "";
    const customers = await query(
      `select id, name, email, company from customers
       where account_id = $1 and ($2 = '' or name ilike '%' || $2 || '%' or email ilike '%' || $2 || '%')
       order by name limit 50`,
      [req.user.account_id, term],
    );
    res.json({ customers });
  }),
);

router.get(
  "/:id",
  asyncRoute(async (req, res) => {
    const customer = await one(
      `select id, name, email, phone, company, notes, updated_at
       from customers where id = $1 and account_id = $2`,
      [req.params.id, req.user.account_id],
    );
    if (!customer) return res.status(404).json({ error: "No such customer." });
    res.json({ customer });
  }),
);

router.put(
  "/:id",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["name", "email"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    const customer = await one(
      `update customers
       set name = $1, email = $2, phone = $3, company = $4, notes = $5, updated_at = now()
       where id = $6 and account_id = $7
       returning id, name, email, phone, company, notes, updated_at`,
      [
        req.body.name,
        req.body.email,
        req.body.phone ?? null,
        req.body.company ?? null,
        req.body.notes ?? null,
        req.params.id,
        req.user.account_id,
      ],
    );
    if (!customer) return res.status(404).json({ error: "No such customer." });
    res.json({ customer });
  }),
);

export default router;
