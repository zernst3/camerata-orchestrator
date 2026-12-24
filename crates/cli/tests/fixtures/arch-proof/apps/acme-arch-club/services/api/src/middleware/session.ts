import { createHash, randomBytes } from "node:crypto";
import type { RequestHandler, Response } from "express";
import { actingAs } from "@club/audit";
import { one, run } from "../db.js";
import { Refusal } from "../lib/refusal.js";

export type Role = "member" | "coach" | "office";

export interface Member {
  id: string;
  email: string;
  name: string;
  role: Role;
}

export const SESSION_COOKIE = "club_session";
export const SESSION_DAYS = 14;

const fingerprint = (token: string) => createHash("sha256").update(token).digest("hex");

/** Starts a session and hands back the token that goes into the cookie. */
export async function startSession(memberId: string): Promise<string> {
  const token = randomBytes(32).toString("base64url");
  await run(
    "insert into sessions (token_hash, member_id, expires_at) values ($1, $2, now() + make_interval(days => $3))",
    [fingerprint(token), memberId, SESSION_DAYS],
  );
  return token;
}

export async function endSession(token: string): Promise<void> {
  await run("delete from sessions where token_hash = $1", [fingerprint(token)]);
}

/** Lets only signed-in people pass and keeps who they are for the handlers. */
export const requireLogin: RequestHandler = async (req, res, next) => {
  const token = req.cookies[SESSION_COOKIE];
  if (typeof token !== "string") throw new Refusal(401, "Please sign in.");
  const member = await one(
    `select m.id, m.email, m.name, m.role
       from sessions s join members m on m.id = s.member_id
      where s.token_hash = $1 and s.expires_at > now()`,
    [fingerprint(token)],
  );
  if (!member) throw new Refusal(401, "Please sign in.");
  res.locals.member = member;
  actingAs(member.id, next);
};

/** The signed-in person of this request. */
export const memberOf = (res: Response): Member => res.locals.member;

/** Lets only people with one of `roles` pass. It stands behind `requireLogin`. */
export function requireRole(...roles: Role[]): RequestHandler {
  return (_req, res, next) => {
    if (!roles.includes(memberOf(res).role)) throw new Refusal(403, "You are not allowed to do this.");
    next();
  };
}
