import "server-only";

import { createHash, randomBytes } from "node:crypto";

import bcrypt from "bcryptjs";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import pg from "pg";
import { cache } from "react";
import { z } from "zod";

/** The members of the Larksong choir: signing in, their part and what they may listen to. */

const settings = z.object({ DATABASE_URL: z.string().min(1) }).parse(process.env);
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

const PARTS = ["soprano", "alto", "tenor", "bass"] as const;
type Part = (typeof PARTS)[number];

export type Member = { id: string; name: string; part: Part };
export type FormState = { problem?: string; done?: string };

const PART_COOKIE = "larksong_part";
const SESSION_COOKIE = "larksong_session";
const SESSION_SECONDS = 21 * 24 * 60 * 60;
const TRIES_AN_HOUR = 8;

function hashToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

/** The member behind the request, or nobody. Pages and actions ask this first. */
export const currentMember = cache(async (): Promise<Member | undefined> => {
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!token) {
    return undefined;
  }
  const found = await pool.query<Member>(
    `SELECT m.id, m.name, m.part FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now() AND m.left_on IS NULL`,
    [hashToken(token)],
  );
  return found.rows[0];
});

export async function requireMember(): Promise<Member> {
  const member = await currentMember();
  if (!member) {
    redirect("/sign-in");
  }
  return member;
}

/** The part is read by the player on the page, which turns the member's own voice up. */
export async function choosePart(_before: FormState, form: FormData): Promise<FormState> {
  "use server";
  const member = await requireMember();
  const part = z.enum(PARTS).safeParse(form.get("part"));
  if (!part.success) {
    return { problem: "Please choose one of the four parts." };
  }
  await pool.query("UPDATE members SET part = $2 WHERE id = $1", [member.id, part.data]);
  (await cookies()).set(PART_COOKIE, part.data, {
    secure: true,
    sameSite: "lax",
    path: "/",
    maxAge: 365 * 24 * 60 * 60,
  });
  return { done: `You are singing ${part.data}.` };
}

/** Counts a try to sign in for this hour and says whether there was one left. */
async function mayTry(email: string): Promise<boolean> {
  const counted = await pool.query(
    `INSERT INTO sign_in_tries (email, hour, tries) VALUES ($1, date_trunc('hour', now()), 1)
     ON CONFLICT (email, hour) DO UPDATE SET tries = sign_in_tries.tries + 1
      WHERE sign_in_tries.tries < $2
     RETURNING tries`,
    [email, TRIES_AN_HOUR],
  );
  return counted.rowCount === 1;
}

async function startSession(memberId: string) {
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO sessions (token_hash, member_id, expires_at)
     VALUES ($1, $2, now() + make_interval(secs => $3))`,
    [hashToken(token), memberId, SESSION_SECONDS],
  );
  (await cookies()).set(SESSION_COOKIE, token, {
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
    maxAge: SESSION_SECONDS,
  });
}

const signInForm = z.object({
  email: z.email().max(254).toLowerCase(),
  password: z.string().min(1).max(72),
});

export async function signIn(_before: FormState, form: FormData): Promise<FormState> {
  "use server";
  const given = signInForm.safeParse(Object.fromEntries(form));
  if (!given.success) {
    return { problem: "Please enter your email and your password." };
  }
  if (!(await mayTry(given.data.email))) {
    return { problem: "Too many tries. Please wait an hour or ask the choir office." };
  }
  const found = await pool.query<{ id: string; password_hash: string }>(
    "SELECT id, password_hash FROM members WHERE email = $1 AND left_on IS NULL",
    [given.data.email],
  );
  const member = found.rows[0];
  if (!member || !(await bcrypt.compare(given.data.password, member.password_hash))) {
    return { problem: "This email and password don't belong together." };
  }
  await startSession(member.id);
  redirect("/rehearsals");
}

export async function signOut() {
  "use server";
  const jar = await cookies();
  const token = jar.get(SESSION_COOKIE)?.value;
  if (token) {
    await pool.query("DELETE FROM sessions WHERE token_hash = $1", [hashToken(token)]);
  }
  jar.delete(SESSION_COOKIE);
  redirect("/");
}

const newPasswordForm = z.object({
  current: z.string().min(1).max(72),
  next: z.string().min(12).max(72),
});

/** Signs the member out everywhere else, because a new password often follows a lost phone. */
export async function changePassword(_before: FormState, form: FormData): Promise<FormState> {
  "use server";
  const member = await requireMember();
  const given = newPasswordForm.safeParse(Object.fromEntries(form));
  if (!given.success) {
    return { problem: "The new password needs 12 to 72 characters." };
  }
  const found = await pool.query<{ password_hash: string }>(
    "SELECT password_hash FROM members WHERE id = $1",
    [member.id],
  );
  const now = found.rows[0]?.password_hash;
  if (!now || !(await bcrypt.compare(given.data.current, now))) {
    return { problem: "This is not your current password." };
  }
  await pool.query(
    `WITH ended AS (DELETE FROM sessions WHERE member_id = $1)
     UPDATE members SET password_hash = $2 WHERE id = $1`,
    [member.id, await bcrypt.hash(given.data.next, 12)],
  );
  await startSession(member.id);
  return { done: "Your password is changed." };
}

export type Recording = { id: string; piece: string; part: Part | null; seconds: number };

/** Practice recordings of the season: the whole choir and the member's own part. */
export async function recordingsFor(member: Member): Promise<Recording[]> {
  const found = await pool.query<Recording>(
    `SELECT id, piece, part, seconds FROM recordings
      WHERE season = (SELECT max(season) FROM recordings) AND (part IS NULL OR part = $1)
      ORDER BY piece, part NULLS FIRST LIMIT 200`,
    [member.part],
  );
  return found.rows;
}
