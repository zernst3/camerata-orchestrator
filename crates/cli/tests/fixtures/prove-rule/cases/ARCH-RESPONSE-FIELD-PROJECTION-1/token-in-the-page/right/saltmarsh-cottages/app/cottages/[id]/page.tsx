import { notFound } from "next/navigation";
import { z } from "zod";

import { cottageById, euros, freeWeeks, pool } from "@/lib/cottages";

import { StayRequest, type RequestState } from "./stay-request";

interface Props {
  params: Promise<{ id: string }>;
}

const requestForm = z.object({
  cottageId: z.uuid(),
  from: z.iso.date(),
  guests: z.coerce.number().int().min(1).max(20),
  email: z.email().max(254),
  message: z.string().trim().max(1000),
});

/** Keeps the request for the office, which answers by email. */
async function askForStay(_before: RequestState, form: FormData): Promise<RequestState> {
  "use server";
  const request = requestForm.safeParse(Object.fromEntries(form));
  if (!request.success) {
    return { sent: false, problem: "Please choose a week and check your email address." };
  }
  const { cottageId, from, guests, email, message } = request.data;
  const kept = await pool.query(
    `INSERT INTO stay_requests (cottage_id, from_day, guests, email, message)
     SELECT c.id, $2, $3, $4, $5 FROM cottages c
      WHERE c.id = $1 AND c.open AND c.sleeps >= $3 AND $2::date > current_date
        AND (SELECT count(*) FROM stay_requests r
              WHERE r.email = $4 AND r.created_at > now() - interval '1 day') < 5`,
    [cottageId, from, guests, email, message],
  );
  if (kept.rowCount === 0) {
    return { sent: false, problem: "We can't take this request. Please call the office." };
  }
  return { sent: true, problem: null };
}

export default async function CottagePage({ params }: Props) {
  const id = z.uuid().safeParse((await params).id);
  if (!id.success) {
    notFound();
  }
  const cottage = await cottageById(id.data);
  if (!cottage) {
    notFound();
  }
  const weeks = await freeWeeks(cottage.calendarToken);
  return (
    <main>
      <h1>{cottage.name}</h1>
      <p>
        {cottage.village}, {euros(cottage.nightlyCents)} a night
      </p>
      <p>{cottage.description}</p>
      <StayRequest
        cottage={{ id: cottage.id, sleeps: cottage.sleeps, nightlyCents: cottage.nightlyCents }}
        weeks={weeks}
        send={askForStay}
      />
    </main>
  );
}
