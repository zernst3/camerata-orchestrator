import { Router } from "express";
import { one, transaction } from "../db.js";
import { requireUser, setSessionCookie } from "../auth.js";
import { hashPassword } from "../passwords.js";
import { asyncRoute, isEmail, isText, missingFields, normalEmail, rejectMissing } from "../validate.js";

const router = Router();

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["email", "name", "password"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    if (!isEmail(req.body.email) || !isText(req.body.name, 200)) {
      return res.status(400).json({ error: "Give a valid email and a name." });
    }
    if (String(req.body.password).length < 10) {
      return res.status(400).json({ error: "Use at least 10 characters for the password." });
    }
    const email = normalEmail(req.body.email);
    const taken = await one("select id from users where email = $1", [email]);
    if (taken) {
      return res.status(409).json({ error: "That email already has an account." });
    }
    const { hash, salt } = await hashPassword(req.body.password);
    let user;
    try {
      // The account and its first user are made together, or neither is.
      user = await transaction(async (tx) => {
        const account = await tx.one("insert into accounts (name) values ($1) returning id", [
          String(req.body.name).trim(),
        ]);
        return tx.one(
          `insert into users (account_id, email, name, role, password_hash, password_salt)
           values ($1, $2, $3, 'admin', $4, $5)
           returning id, email, name, role`,
          [account.id, email, String(req.body.name).trim(), hash, salt],
        );
      });
    } catch (error) {
      // Two sign ups with one email at once: the unique email lets one through.
      if (error.code === "23505") {
        return res.status(409).json({ error: "That email already has an account." });
      }
      throw error;
    }
    setSessionCookie(res, user.id, { remember: true });
    res.status(201).json({ user });
  }),
);

router.get("/me", requireUser, (req, res) => {
  const { id, email, name, role } = req.user;
  res.json({ user: { id, email, name, role } });
});

export default router;
