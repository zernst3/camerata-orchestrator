/** The hours at the press: which are free, which a family has booked, booking one and giving it back. */
import { z } from "zod";

import { type Answer, supabase } from "./account";

const hour = z.object({ id: z.uuid(), starts_at: z.iso.datetime({ offset: true }) });
export type Hour = z.infer<typeof hour>;

const booking = z.object({
  id: z.uuid(),
  kilos: z.number().int(),
  press_hours: hour,
});
export type Booking = z.infer<typeof booking>;

const kilosBrought = z.number().int().min(20).max(400);

export async function freeHours(): Promise<Hour[]> {
  const { data, error } = await supabase.rpc("free_hours");
  if (error) throw error;
  return z.array(hour).parse(data);
}

/** The policies of the table show each family only its own bookings. */
export async function myBookings(): Promise<Booking[]> {
  const { data, error } = await supabase
    .from("bookings")
    .select("id, kilos, press_hours!inner (id, starts_at)")
    .gt("press_hours.starts_at", new Date().toISOString())
    .order("press_hours(starts_at)")
    .limit(50);
  if (error) throw error;
  return z.array(booking).parse(data);
}

export async function book(wanted: Hour, kilos: number): Promise<Answer> {
  if (!kilosBrought.safeParse(kilos).success) {
    return { ok: false, message: "The press takes 20 to 400 kilos in an hour." };
  }
  const { error } = await supabase.from("bookings").insert({ hour_id: wanted.id, kilos });
  if (error?.code === "23505") {
    return { ok: false, message: "Another family was faster. Please choose another hour." };
  }
  if (error) {
    console.error("hour not booked", error.code);
    return { ok: false, message: "The hour was not booked. Please try again." };
  }
  return { ok: true, message: `The press is yours on ${wording(wanted)}.` };
}

export async function giveBack(booked: Booking): Promise<Answer> {
  const { data, error } = await supabase
    .from("bookings")
    .delete()
    .eq("id", booked.id)
    .select("id");
  if (error) {
    console.error("hour not given back", error.code);
    return { ok: false, message: "The hour is still yours. Please try again." };
  }
  if (data.length === 0) return { ok: false, message: "This hour has begun or is given back already." };
  return { ok: true, message: "Thank you. Another family can use the hour now." };
}

const when = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Europe/London",
  weekday: "long",
  day: "numeric",
  month: "long",
  hour: "2-digit",
  minute: "2-digit",
});

/** "Saturday 3 October at 09:00", on the clock of the village */
export function wording({ starts_at }: Hour): string {
  return when.format(new Date(starts_at));
}
