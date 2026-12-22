import { Router } from "express";
import { one, query } from "../db.js";
import { asyncRoute } from "../validate.js";

const router = Router();

router.get(
  "/users",
  asyncRoute(async (req, res) => {
    const users = await query(
      "select id, email, name, role, created_at from users where account_id = $1 order by name",
      [req.user.account_id],
    );
    res.json({ users });
  }),
);

router.patch(
  "/users/:id/role",
  asyncRoute(async (req, res) => {
    if (!["agent", "admin"].includes(req.body.role)) {
      return res.status(400).json({ error: "Unknown role." });
    }
    const user = await one(
      "update users set role = $1 where id = $2 and account_id = $3 returning id, email, name, role",
      [req.body.role, req.params.id, req.user.account_id],
    );
    if (!user) return res.status(404).json({ error: "No such user." });
    res.json({ user });
  }),
);

export default router;
