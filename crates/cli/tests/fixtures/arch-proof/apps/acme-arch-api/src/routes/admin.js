import { Router } from "express";
import { query, transaction } from "../db.js";
import { asyncRoute, uuidParam } from "../validate.js";

const router = Router();
router.param("id", uuidParam);

const TEAM_LIMIT = 500;

router.get(
  "/users",
  asyncRoute(async (req, res) => {
    const users = await query(
      "select id, email, name, role, created_at from users where account_id = $1 order by name limit $2",
      [req.user.account_id, TEAM_LIMIT],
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
    // An account keeps at least one admin, or nobody could manage its team again. The admins
    // are locked first, so two changes at once cannot each leave the other as the last one.
    const user = await transaction(async (tx) => {
      const admins = await tx.query(
        "select id from users where account_id = $1 and role = 'admin' for update",
        [req.user.account_id],
      );
      if (req.body.role !== "admin" && admins.every((admin) => admin.id === req.params.id)) {
        return "last admin";
      }
      const before = await tx.one(
        "select role from users where id = $1 and account_id = $2 for update",
        [req.params.id, req.user.account_id],
      );
      if (!before) return null;
      const changed = await tx.one(
        "update users set role = $1 where id = $2 and account_id = $3 returning id, email, name, role",
        [req.body.role, req.params.id, req.user.account_id],
      );
      if (before.role !== changed.role) {
        await tx.query(
          "insert into role_changes (user_id, changed_by, old_role, new_role) values ($1, $2, $3, $4)",
          [changed.id, req.user.id, before.role, changed.role],
        );
      }
      return changed;
    });
    if (user === "last admin") {
      return res.status(409).json({ error: "An account needs at least one admin." });
    }
    if (!user) return res.status(404).json({ error: "No such user." });
    res.json({ user });
  }),
);

export default router;
