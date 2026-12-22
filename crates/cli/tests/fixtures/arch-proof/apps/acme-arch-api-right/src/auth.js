import crypto from "node:crypto";
import { config } from "./config.js";
import { one } from "./db.js";

const SESSION_DAYS = 14;

function sign(payload) {
  return crypto.createHmac("sha256", config.sessionSecret).update(payload).digest("base64url");
}

export function signSession(userId) {
  const payload = Buffer.from(JSON.stringify({ userId, issuedAt: Date.now() })).toString("base64url");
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
  if (Date.now() - session.issuedAt > SESSION_DAYS * 24 * 60 * 60 * 1000) return null;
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
