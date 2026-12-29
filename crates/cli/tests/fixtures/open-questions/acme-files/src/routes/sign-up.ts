import { randomUUID } from "node:crypto";
import { inngest } from "../client";
import { db } from "../db";

export async function signUp(req: Request) {
  const { email } = await req.json();
  const token = await db.tokens.create(email, randomUUID());
  const link = `https://files.example.com/confirm?token=${token}`;
  await inngest.send({ name: "mail/requested", data: { to: email, link } });
  return new Response(null, { status: 204 });
}
