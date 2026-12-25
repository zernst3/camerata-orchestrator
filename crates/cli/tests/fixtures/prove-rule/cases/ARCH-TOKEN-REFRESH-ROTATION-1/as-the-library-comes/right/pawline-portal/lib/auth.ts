import "server-only";

import { createHash } from "node:crypto";

import bcrypt from "bcryptjs";
import type { NextAuthOptions } from "next-auth";
import { getServerSession } from "next-auth/next";
import CredentialsProvider from "next-auth/providers/credentials";
import { cookies } from "next/headers";
import pg from "pg";
import { z } from "zod";

/** Who is asking: the owners of the animals at home, and the front desk of the Pawline practice. */

declare module "next-auth" {
  interface User {
    loginVersion: number;
  }
  interface Session {
    ownerId: string;
    loginVersion: number;
  }
}

declare module "next-auth/jwt" {
  interface JWT {
    ownerId: string;
    loginVersion: number;
  }
}

const settings = z
  .object({ DATABASE_URL: z.string().min(1), NEXTAUTH_SECRET: z.string().min(32) })
  .parse(process.env);
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

const DESK_COOKIE = "pawline_desk";
const TRIES_AN_HOUR = 8;

export type Owner = { id: string };
export type Desk = { id: string; room: string };

const signInForm = z.object({
  email: z.email().max(254).toLowerCase(),
  password: z.string().min(1).max(72),
});

/** The tablet at the front desk stays signed in for a month; the practice ends that on its list. */
export async function currentDesk(): Promise<Desk | undefined> {
  const token = (await cookies()).get(DESK_COOKIE)?.value;
  if (!token) {
    return undefined;
  }
  const found = await pool.query<Desk>(
    `SELECT id, room FROM desk_sessions
      WHERE token_hash = $1 AND ended_at IS NULL AND started_at > now() - interval '30 days'`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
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

async function ownerWithPassword(email: string, password: string) {
  const found = await pool.query<{
    id: string;
    name: string;
    password_hash: string;
    login_version: number;
  }>(
    `SELECT id, name, password_hash, login_version FROM owners
      WHERE email = $1 AND blocked_at IS NULL`,
    [email],
  );
  const owner = found.rows[0];
  if (!owner || !(await bcrypt.compare(password, owner.password_hash))) {
    return null;
  }
  return { id: owner.id, name: owner.name, loginVersion: owner.login_version };
}

export const authOptions: NextAuthOptions = {
  secret: settings.NEXTAUTH_SECRET,
  session: { strategy: "jwt" },
  pages: { signIn: "/sign-in", error: "/sign-in" },
  providers: [
    CredentialsProvider({
      name: "Pawline",
      credentials: {
        email: { label: "Email", type: "email" },
        password: { label: "Password", type: "password" },
      },
      async authorize(given) {
        const form = signInForm.safeParse(given);
        if (!form.success || !(await mayTry(form.data.email))) {
          return null;
        }
        return ownerWithPassword(form.data.email, form.data.password);
      },
    }),
  ],
  callbacks: {
    jwt({ token, user }) {
      if (user) {
        token.ownerId = user.id;
        token.loginVersion = user.loginVersion;
      }
      return token;
    },
    session({ session, token }) {
      session.ownerId = token.ownerId;
      session.loginVersion = token.loginVersion;
      return session;
    },
  },
  events: {
    async signOut({ token }) {
      await pool.query(
        "UPDATE owners SET login_version = login_version + 1 WHERE id = $1 AND login_version = $2",
        [token.ownerId, token.loginVersion],
      );
    },
  },
};

/** The owner behind the request, or nobody. Pages and routes ask this first. */
export async function currentOwner(): Promise<Owner | undefined> {
  const session = await getServerSession(authOptions);
  if (!session?.ownerId) {
    return undefined;
  }
  const found = await pool.query<Owner>(
    "SELECT id FROM owners WHERE id = $1 AND login_version = $2 AND blocked_at IS NULL",
    [session.ownerId, session.loginVersion],
  );
  return found.rows[0];
}

export async function changePassword(owner: Owner, current: string, next: string) {
  const password = z.string().min(12).max(72).safeParse(next);
  if (!password.success) {
    return { problem: "The new password needs 12 to 72 characters." };
  }
  const found = await pool.query<{ password_hash: string }>(
    "SELECT password_hash FROM owners WHERE id = $1",
    [owner.id],
  );
  const now = found.rows[0]?.password_hash;
  if (!now || !(await bcrypt.compare(current.slice(0, 72), now))) {
    return { problem: "This is not your current password." };
  }
  await pool.query(
    "UPDATE owners SET password_hash = $2, login_version = login_version + 1 WHERE id = $1",
    [owner.id, await bcrypt.hash(password.data, 12)],
  );
  return { done: "Your password is changed." };
}

/** For the front desk: this owner can't use the portal any more, for example after unpaid bills. */
export async function blockOwner(desk: Desk, ownerId: string, reason: string): Promise<boolean> {
  const blocked = await pool.query(
    `UPDATE owners SET blocked_at = now(), blocked_by = $2, blocked_reason = $3
      WHERE id = $1 AND blocked_at IS NULL`,
    [ownerId, desk.id, reason.slice(0, 500)],
  );
  return blocked.rowCount === 1;
}
