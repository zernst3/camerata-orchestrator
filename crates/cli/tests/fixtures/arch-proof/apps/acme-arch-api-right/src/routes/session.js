import { Router } from "express";
import { one } from "../db.js";
import { setSessionCookie } from "../auth.js";
import { UNKNOWN_USER, passwordMatches } from "../passwords.js";
import { asyncRoute, missingFields, normalEmail, rejectMissing } from "../validate.js";
import {
  clearFailures,
  noteFailure,
  oneAttemptAtATime,
  tooManyFailures,
} from "../lib/loginThrottle.js";

const router = Router();

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["email", "password"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    const email = normalEmail(req.body.email);
    // A cheap look first, so an email over the limit costs no hashing.
    if (await tooManyFailures(email)) {
      return res.status(429).json({ error: "Too many attempts. Try again in a few minutes." });
    }
    const found = await one(
      "select id, email, name, role, password_hash, password_salt from users where email = $1",
      [email],
    );
    // An unknown email is hashed too, so the answer takes as long either way.
    const matches = await passwordMatches(req.body.password, found ?? UNKNOWN_USER);
    // The hash is done; only the count and its note are taken one attempt at a time, so guesses
    // sent at once cannot all pass the limit and no connection waits on a hash.
    const outcome = await oneAttemptAtATime(email, async (tx) => {
      if (await tooManyFailures(email, tx)) return "too many";
      if (!found || !matches) {
        await noteFailure(email, tx);
        return "no match";
      }
      await clearFailures(email, tx);
      return found;
    });
    if (outcome === "too many") {
      return res.status(429).json({ error: "Too many attempts. Try again in a few minutes." });
    }
    if (outcome === "no match") {
      return res.status(401).json({ error: "That email and password do not match." });
    }
    const user = outcome;
    setSessionCookie(res, user.id, { remember: req.body.remember === true });
    res.json({ user: { id: user.id, email: user.email, name: user.name, role: user.role } });
  }),
);

router.delete("/", (req, res) => {
  res.clearCookie("session");
  res.status(204).end();
});

export default router;
