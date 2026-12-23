import crypto from "node:crypto";
import { config } from "./config.js";
import { one } from "./db.js";

export const SESSION_DAYS = 14;
// A sign in that is not to be remembered lasts the browser session and at most a day.
const SHORT_SESSION_DAYS = 1;

function sign(payload) {
  return crypto.createHmac("sha256", config.sessionSecret).update(payload).digest("base64url");
}

// Sets the session cookie. "Keep me signed in" keeps it for the session's days; otherwise it ends
// with the browser and the session lasts a day. Sign up and sign in both set it here.
export function setSessionCookie(res, userId, { remember }) {
  res.cookie("session", signSession(userId, { remember }), {
    httpOnly: true,
    sameSite: "lax",
    secure: true,
    ...(remember ? { maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000 } : {}),
  });
}

export function signSession(userId, { remember = true } = {}) {
  const days = remember ? SESSION_DAYS : SHORT_SESSION_DAYS;
  const payload = Buffer.from(JSON.stringify({ userId, issuedAt: Date.now(), days })).toString(
    "base64url",
  );
  return `${payload}.${sign(payload)}`;
}

function readSession(token) {
  if (typeof token !== "string") return null;
  const [payload, signature] = token.split(".");
  if (!payload || !signature) return null;
  const expected = sign(payload);
  if (signature.length !== expected.length) return null;
  if (!crypto.timingSafeEqual(Buffer.from(signature), Buffer.from(expected))) return null;
  const session = JSON.parse(Buffer.from(payload, "base64url").toString("utf8"));
  const days = Math.min(session.days ?? SESSION_DAYS, SESSION_DAYS);
  if (Date.now() - session.issuedAt > days * 24 * 60 * 60 * 1000) return null;
  return session;
}

export async function requireUser(req, res, next) {
  try {
    const session = readSession(req.cookies?.session);
    if (!session) {
      return res.status(401).json({ error: "Sign in to continue." });
    }
    const user = await one(
      "select id, email, name, role, account_id from users where id = $1",
      [session.userId],
    );
    if (!user) {
      return res.status(401).json({ error: "Sign in to continue." });
    }
    req.user = user;
    next();
  } catch (error) {
    next(error);
  }
}

export function requireRole(role) {
  return (req, res, next) => {
    if (req.user?.role !== role) {
      return res.status(403).json({ error: "You do not have access to this." });
    }
    next();
  };
}
