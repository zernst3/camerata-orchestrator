import { z } from "zod";
import { queueMail } from "./mail.js";

const Slip = z.object({
  to: z.string().email().max(200),
  subject: z.string().trim().min(1).max(150),
  words: z.string().trim().min(1).max(3_000),
});

/** Sends on what a member has written about a page of the club. */
export async function passAlong(slip: unknown): Promise<void> {
  const { to, subject, words } = Slip.parse(slip);
  await queueMail({ to, subject, body: words });
}
