import { createHash, randomBytes } from "node:crypto";
import type { RequestHandler } from "express";
import { parse } from "cookie";
import { accounts } from "./accounts";
import { sessions } from "./sessions";

const HOURS = 12;

function digest(token: string) {
  return createHash("sha256").update(token).digest("hex");
}

export async function signIn(input: { email: string; password: string }) {
  const account = await accounts.verifyPassword(input.email, input.password);
  if (!account) return null;
  const token = randomBytes(32).toString("base64url");
  const expiresAt = new Date(Date.now() + HOURS * 3_600_000);
  await sessions.create({ id: digest(token), accountId: account.id, expiresAt });
  return token;
}

export async function endSession(id: string) {
  await sessions.remove(id);
}

export const requireSession: RequestHandler = async (req, res, next) => {
  const token = parse(req.headers.cookie ?? "")["__Host-session"];
  const session = token ? await sessions.findActive(digest(token)) : null;
  if (!session) {
    res.status(401).json({ code: "sign_in_required" });
    return;
  }
  res.locals.sessionId = session.id;
  res.locals.accountId = session.accountId;
  next();
};
