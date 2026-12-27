import { z } from "zod";
import { config } from "../config.js";
import { queueMail } from "./mail.js";

const Slip = z.object({ to: z.string().email().max(200) });

/** Tells somebody whom a member names about a page of the club. The text is the club's own. */
export async function passAlong(slip: unknown, page: { title: string; path: string }): Promise<void> {
  const { to } = Slip.parse(slip);
  await queueMail({ to, subject: `A tip from Acme Club: ${page.title}`, body: `See ${config.SITE_URL}${page.path}.` });
}
