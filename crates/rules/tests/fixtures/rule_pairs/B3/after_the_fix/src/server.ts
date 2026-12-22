import express from "express";
import helmet from "helmet";
import { rateLimit } from "express-rate-limit";
import { z } from "zod";
import { accounts } from "./accounts";
import { handleError } from "./errors";
import { refuseOtherSites } from "./same-origin";
import { endSession, requireSession, signIn } from "./session";

const app = express();
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 60 }));
app.use(express.json({ limit: "20kb" }));
app.use(refuseOtherSites);

const Credentials = z.object({ email: z.email(), password: z.string().min(1).max(200) });
const Email = z.object({ email: z.email() });

app.post("/session", async (req, res) => {
  const input = Credentials.safeParse(req.body);
  if (!input.success) return res.status(400).json({ code: "invalid_input" });
  const token = await signIn(input.data);
  if (!token) return res.status(401).json({ code: "wrong_credentials" });
  res.cookie("__Host-session", token, { httpOnly: true, secure: true, sameSite: "lax", path: "/" });
  return res.status(204).end();
});

app.delete("/session", requireSession, async (_req, res) => {
  await endSession(res.locals.sessionId);
  res.clearCookie("__Host-session", { secure: true, path: "/" });
  res.status(204).end();
});

app.post("/email", requireSession, async (req, res) => {
  const input = Email.safeParse(req.body);
  if (!input.success) return res.status(400).json({ code: "invalid_input" });
  await accounts.requestEmailChange(res.locals.accountId, input.data.email);
  return res.status(202).json({ code: "confirmation_sent" });
});

app.use(handleError);
app.listen(Number(process.env.PORT ?? 3000));
