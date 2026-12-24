import { Router } from "express";
import { one } from "../db.js";
import { setSessionCookie } from "../auth.js";
import { passwordMatches } from "../passwords.js";
import { asyncRoute, missingFields, normalEmail, rejectMissing } from "../validate.js";
import { clearFailures, noteFailure, tooManyFailures } from "../lib/loginThrottle.js";

const router = Router();

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["email", "password"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    const email = normalEmail(req.body.email);
    if (tooManyFailures(email)) {
      return res.status(429).json({ error: "Too many attempts. Try again in a few minutes." });
    }
    const user = await one(
      "select id, email, name, role, password_hash, password_salt from users where email = $1",
      [email],
    );
    if (!user || !(await passwordMatches(req.body.password, user))) {
      noteFailure(email);
      return res.status(401).json({ error: "That email and password do not match." });
    }
    clearFailures(email);
    setSessionCookie(res, user.id, { remember: req.body.remember === true });
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role } });
  }),
);

router.delete("/", (req, res) => {
  res.clearCookie("session");
  res.status(204).end();
});

export default router;
