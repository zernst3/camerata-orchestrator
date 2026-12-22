import crypto from "node:crypto";
import { Router } from "express";
import { one } from "../db.js";
import { signSession } from "../auth.js";
import { asyncRoute, missingFields, rejectMissing } from "../validate.js";
import { clearFailures, noteFailure, tooManyFailures } from "../lib/loginThrottle.js";

const router = Router();

function passwordMatches(password, user) {
  const hash = crypto.scryptSync(String(password), user.password_salt, 64);
  return crypto.timingSafeEqual(hash, Buffer.from(user.password_hash, "hex"));
}

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["email", "password"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    const email = String(req.body.email).trim().toLowerCase();
    if (await tooManyFailures(email)) {
      return res.status(429).json({ error: "Too many attempts. Try again in a few minutes." });
    }
    const user = await one(
      "select id, email, name, role, password_hash, password_salt from users where email = $1",
      [email],
    );
    if (!user || !passwordMatches(req.body.password, user)) {
      await noteFailure(email);
      return res.status(401).json({ error: "That email and password do not match." });
    }
    await clearFailures(email);
    res.cookie("session", signSession(user.id), { httpOnly: true, sameSite: "lax", secure: true });
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role } });
  }),
);

router.delete("/", (req, res) => {
  res.clearCookie("session");
  res.status(204).end();
});

export default router;
