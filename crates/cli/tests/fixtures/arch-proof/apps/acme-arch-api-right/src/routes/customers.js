import { Router } from "express";
import { one, query } from "../db.js";
import { requireUser } from "../auth.js";
import { asyncRoute, isEmail, isText, missingFields, rejectMissing, uuidParam } from "../validate.js";

function optionalText(value, max) {
  return value === undefined || value === null || (typeof value === "string" && value.length <= max);
}

const router = Router();
router.use(requireUser);
router.param("id", uuidParam);

router.get(
  "/",
  asyncRoute(async (req, res) => {
    // The term is matched as typed: % and _ in it are not wildcards.
    const term = typeof req.query.q === "string" ? req.query.q.trim().replace(/[\\%_]/g, "\\$&") : "";
    const customers = await query(
      `select id, name, email, company from customers
       where account_id = $1
         and ($2 = '' or name ilike '%' || $2 || '%' escape '\\' or email ilike '%' || $2 || '%' escape '\\')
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
    const missing = missingFields(req.body, ["name", "email", "updated_at"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    if (
      !isText(req.body.name, 200) ||
      !isEmail(req.body.email) ||
      !optionalText(req.body.phone, 50) ||
      !optionalText(req.body.company, 200) ||
      !optionalText(req.body.notes, 5000)
    ) {
      return res.status(400).json({ error: "Give a name, a valid email and shorter details." });
    }
    if (typeof req.body.updated_at !== "string" || Number.isNaN(Date.parse(req.body.updated_at))) {
      return res.status(400).json({ error: "Say which version of the customer was edited." });
    }
    // Saved only over the version the editor read (`updated_at`, as the API sent it), so a save
    // never drops a change someone else made in between.
    const customer = await one(
      `update customers
       set name = $1, email = $2, phone = $3, company = $4, notes = $5, updated_at = now()
       where id = $6 and account_id = $7
         and date_trunc('milliseconds', updated_at) = $8::timestamptz
       returning id, name, email, phone, company, notes, updated_at`,
      [
        req.body.name.trim(),
        req.body.email.trim(),
        req.body.phone ?? null,
        req.body.company ?? null,
        req.body.notes ?? null,
        req.params.id,
        req.user.account_id,
        req.body.updated_at,
      ],
    );
    if (!customer) {
      const exists = await one("select id from customers where id = $1 and account_id = $2", [
        req.params.id,
        req.user.account_id,
      ]);
      if (!exists) return res.status(404).json({ error: "No such customer." });
      return res
        .status(409)
        .json({ error: "Someone else changed this customer. Reload to see their changes." });
    }
    res.json({ customer });
  }),
);

export default router;
