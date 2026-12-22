import crypto from "node:crypto";
import { Router } from "express";
import { one } from "../db.js";
import { requireUser, signSession } from "../auth.js";
import { asyncRoute, missingFields, rejectMissing } from "../validate.js";

const router = Router();

function hashPassword(password) {
  const salt = crypto.randomBytes(16).toString("hex");
  const hash = crypto.scryptSync(String(password), salt, 64).toString("hex");
  return { hash, salt };
}

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["email", "name", "password"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    if (String(req.body.password).length < 10) {
      return res.status(400).json({ error: "Use at least 10 characters for the password." });
    }
    const email = String(req.body.email).trim().toLowerCase();
    const taken = await one("select id from users where email = $1", [email]);
    if (taken) {
      return res.status(409).json({ error: "That email already has an account." });
    }
    const { hash, salt } = hashPassword(req.body.password);
    const account = await one("insert into accounts (name) values ($1) returning id", [
      String(req.body.name).trim(),
    ]);
    const user = await one(
      `insert into users (account_id, email, name, role, password_hash, password_salt)
       values ($1, $2, $3, 'admin', $4, $5)
       returning id, email, name, role`,
      [account.id, email, String(req.body.name).trim(), hash, salt],
    );
    res.cookie("session", signSession(user.id), { httpOnly: true, sameSite: "lax", secure: true });
    res.status(201).json({ user });
  }),
);

router.get("/me", requireUser, (req, res) => {
  const { id, email, name, role } = req.user;
  res.json({ user: { id, email, name, role } });
});

export default router;
