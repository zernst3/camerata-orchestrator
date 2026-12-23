import { createHash, randomBytes } from "node:crypto";
import { Router, type CookieOptions } from "express";
import { z } from "zod";
import { many, one, run, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { hashPassword, isPassword } from "../lib/passwords.js";
import { Refusal } from "../lib/refusal.js";
import { config } from "../config.js";
import {
  SESSION_COOKIE,
  SESSION_DAYS,
  endSession,
  memberOf,
  requireLogin,
  startSession,
} from "../middleware/session.js";

const COOKIE: CookieOptions = {
  httpOnly: true,
  secure: true,
  sameSite: "lax",
  path: "/",
};

const Email = z
  .string()
  .trim()
  .toLowerCase()
  .email()
  .max(200);
const NewPassword = z.string().min(10).max(200);
const Token = z.string().min(20).max(200);

const fingerprint = (token: string) => createHash("sha256").update(token).digest("hex");

/** A hash that no password fits, so an unknown address takes as long as a known one. */
const NOBODY = `${"0".repeat(32)}:${"0".repeat(128)}`;

export const authRoutes = Router();

// ── Signing in and out ──────────────────────────────────────────────────────

const Login = z.object({ email: Email, password: z.string().max(200) });

authRoutes.post("/login", async (req, res) => {
  const { email, password } = Login.parse(req.body);
  const member = await one("select id, name, role, password_hash from members where email = $1", [email]);
  const right = await isPassword(password, member?.password_hash ?? NOBODY);
  if (!member || !right) throw new Refusal(401, "The email address or the password is not right.");

  const token = await startSession(member.id);
  res.cookie(SESSION_COOKIE, token, { ...COOKIE, maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000 });
  res.json({ id: member.id, name: member.name, role: member.role });
});

authRoutes.post("/logout", async (req, res) => {
  const token = req.cookies[SESSION_COOKIE];
  if (typeof token === "string") await endSession(token);
  res.clearCookie(SESSION_COOKIE, COOKIE);
  res.status(204).end();
});

/** Where this person is signed in, for the page "My account". */
authRoutes.get("/sessions", requireLogin, async (_req, res) => {
  const sessions = await many(
    `select left(token_hash, 12) as id, expires_at
       from sessions
      where member_id = $1 and expires_at > now()
      order by expires_at desc
      limit 50`,
    [memberOf(res).id],
  );
  res.json({ sessions });
});

authRoutes.delete("/sessions", requireLogin, async (_req, res) => {
  await run("delete from sessions where member_id = $1", [memberOf(res).id]);
  res.clearCookie(SESSION_COOKIE, COOKIE);
  res.status(204).end();
});

// ── Joining the club ────────────────────────────────────────────────────────

const Application = z.object({
  name: z.string().trim().min(1).max(120),
  email: Email,
  phone: z.string().trim().max(30).optional(),
  password: NewPassword,
  role: z.enum(["member", "coach", "office"]).default("member"),
});

/** A new account. The worker opens it a few minutes later and sends the welcome mail. */
authRoutes.post("/join", async (req, res) => {
  const form = Application.parse(req.body);
  const known = await one("select 1 from members where email = $1", [form.email]);
  if (!known) {
    await run(
      `insert into applications (email, name, phone, password_hash, wanted_role)
       values ($1, $2, $3, $4, $5)
       on conflict (email) where state = 'open' do nothing`,
      [form.email, form.name, form.phone ?? null, await hashPassword(form.password), form.role],
    );
  } else {
    // The page says the same in both cases. Only the owner of the address learns more.
    await queueMail({
      to: form.email,
      subject: "You have an account already",
      body: `Someone tried to join with this address. You can sign in at ${config.SITE_URL}/login.`,
    });
  }
  res.status(202).json({ message: "Thank you. You will get a mail within the hour." });
});

// ── Passwords ───────────────────────────────────────────────────────────────

const ChangePassword = z.object({ current: z.string().max(200), next: NewPassword });

authRoutes.put("/password", requireLogin, async (req, res) => {
  const { current, next } = ChangePassword.parse(req.body);
  const me = memberOf(res);
  const row = await one("select password_hash from members where id = $1", [me.id]);
  if (!row || !(await isPassword(current, row.password_hash))) {
    throw new Refusal(400, "Your current password is not right.");
  }
  const hash = await hashPassword(next);
  await together(async (tx) => {
    await tx.query("update members set password_hash = $2 where id = $1", [me.id, hash]);
    // Every other device has to sign in again.
    await tx.query("delete from sessions where member_id = $1", [me.id]);
    await queueMail(
      {
        to: me.email,
        subject: "Your password was changed",
        body: "If this was not you, please call the office.",
      },
      tx,
    );
  });
  const token = await startSession(me.id);
  res.cookie(SESSION_COOKIE, token, { ...COOKIE, maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000 });
  res.status(204).end();
});

const Forgot = z.object({ email: Email });

authRoutes.post("/forgot", async (req, res) => {
  const { email } = Forgot.parse(req.body);
  const member = await one("select id from members where email = $1", [email]);
  if (member) {
    const token = randomBytes(32).toString("base64url");
    await run(
      "insert into password_resets (token_hash, member_id, expires_at) values ($1, $2, now() + interval '1 hour')",
      [fingerprint(token), member.id],
    );
    await queueMail({
      to: email,
      subject: "Choose a new password",
      body: `This link works for one hour: ${config.SITE_URL}/reset?token=${token}`,
    });
  }
  // The answer is the same for every address, so nobody can find out who is a member.
  res.json({ message: "If we know this address, a mail with a link is on its way." });
});

const Reset = z.object({ token: Token, password: NewPassword });

authRoutes.post("/reset", async (req, res) => {
  const { token, password } = Reset.parse(req.body);
  const hash = await hashPassword(password);
  const memberId = await together(async (tx) => {
    const used = await tx.query(
      "delete from password_resets where token_hash = $1 and expires_at > now() returning member_id",
      [fingerprint(token)],
    );
    const row = used.rows[0];
    if (!row) throw new Refusal(400, "This link is too old. Please ask for a new one.");
    await tx.query("update members set password_hash = $2 where id = $1", [row.member_id, hash]);
    await tx.query("delete from sessions where member_id = $1", [row.member_id]);
    return row.member_id as string;
  });
  const session = await startSession(memberId);
  res.cookie(SESSION_COOKIE, session, { ...COOKIE, maxAge: SESSION_DAYS * 24 * 60 * 60 * 1000 });
  res.status(204).end();
});

// ── The email address ───────────────────────────────────────────────────────

const ChangeEmail = z.object({ email: Email, password: z.string().max(200) });

authRoutes.put("/email", requireLogin, async (req, res) => {
  const { email, password } = ChangeEmail.parse(req.body);
  const me = memberOf(res);
  const row = await one("select password_hash from members where id = $1", [me.id]);
  if (!row || !(await isPassword(password, row.password_hash))) {
    throw new Refusal(400, "Your password is not right.");
  }
  const changed = await run(
    `update members set email = $2
      where id = $1 and not exists (select 1 from members where email = $2)`,
    [me.id, email],
  );
  if (changed === 0) throw new Refusal(409, "This address is in use already.");
  await queueMail({
    to: me.email,
    subject: "Your address was changed",
    body: `From now on we write to ${email}. If this was not you, please call the office.`,
  });
  res.status(204).end();
});
