import { Router } from "express";
import { sessions } from "./services";

export const auth = Router();

auth.post("/token", async (req, res) => {
  const token = await sessions.issue(req.body.email, req.body.password);
  if (!token) return res.status(401).json({ error: { code: "BAD_LOGIN", message: "Try again." } });
  res.set("Cache-Control", "private, no-cache, max-age=0");
  return res.json({ access_token: token });
});
