import { createHmac, timingSafeEqual } from "node:crypto";

import { initializeApp } from "firebase-admin/app";
import { getFirestore } from "firebase-admin/firestore";
import { defineSecret } from "firebase-functions/params";
import { onRequest } from "firebase-functions/v2/https";
import { z } from "zod";

initializeApp();
const db = getFirestore();
const calendarSecret = defineSecret("GARDENS_CALENDAR_SECRET");

const event = z.object({
  id: z.string().regex(/^[a-z0-9-]{1,60}$/),
  cancelled: z.boolean(),
  title: z.string().min(1).max(120),
  place: z.string().min(1).max(120),
  day: z.iso.date(),
});

/** The calendar signs "<seconds>.<body>" and sends both parts in its headers. */
function isSigned(sent: string, signature: string, body: Buffer): boolean {
  if (!(Math.abs(Date.now() / 1000 - Number(sent)) < 300)) {
    return false;
  }
  const expected = createHmac("sha256", calendarSecret.value()).update(`${sent}.`).update(body).digest();
  const given = Buffer.from(signature, "hex");
  return given.length === expected.length && timingSafeEqual(given, expected);
}

/** The shared calendar of the botanical gardens calls this when a swap day is new or changes. */
export const swapDayChanged = onRequest(
  { region: "europe-west2", maxInstances: 3, secrets: [calendarSecret] },
  async (request, response) => {
    if (request.method !== "POST") {
      response.status(405).end();
      return;
    }
    const sent = request.get("calendar-time") ?? "";
    if (!isSigned(sent, request.get("calendar-signature") ?? "", request.rawBody)) {
      response.status(401).end();
      return;
    }
    const change = event.safeParse(request.body);
    if (!change.success) {
      response.status(400).end();
      return;
    }
    const { id, cancelled, ...day } = change.data;
    const entry = db.collection("swapDays").doc(id);
    await (cancelled ? entry.delete() : entry.set(day));
    response.status(204).end();
  },
);
