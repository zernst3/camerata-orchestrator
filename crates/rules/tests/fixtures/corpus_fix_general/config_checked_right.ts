// lib/env.ts
import { z } from "zod";

export const env = z
  .object({ APP_URL: z.string().url(), RESEND_API_KEY: z.string().min(1) })
  .parse(process.env);

// lib/invite.ts
import { env } from "./env";

const resend = new Resend(env.RESEND_API_KEY);

export async function sendInvite(email: string, token: string) {
  const { error } = await resend.emails.send({
    from: "team@example.com",
    to: email,
    subject: "Your invitation",
    html: `<a href="${env.APP_URL}/join/${token}">Join</a>`,
  });
  if (error) throw error;
}
