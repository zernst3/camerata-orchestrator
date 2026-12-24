import { Router } from "express";
import { sessions } from "./services";

export const auth = Router();

auth.get("/session", async (req, res) => {
  res.set("Cache-Control", "private, no-cache, max-age=0");
  const session = await sessions.renew(req.headers.cookie);
  if (!session) return res.status(401).json({ error: { code: "SIGNED_OUT", message: "Sign in." } });
  return res.json({ access_token: session.accessToken, email: session.email });
});
