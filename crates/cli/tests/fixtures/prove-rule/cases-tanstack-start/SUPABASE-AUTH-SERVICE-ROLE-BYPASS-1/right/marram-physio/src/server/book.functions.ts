import { createMiddleware, createServerFn } from "@tanstack/react-start";
import { setResponseHeader } from "@tanstack/react-start/server";
import { z } from "zod";

import { practiceBook, signedInUser } from "./supabase.server";

const signedIn = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const userId = await signedInUser();
  if (!userId) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { userId } });
});

function failed(what: string, code: string): Error {
  console.error(`${what} failed`, code);
  return new Error("The practice book did not answer. Please try again.");
}

/** Stops the work when the user is not on the staff of the practice. */
async function mustWorkAt(userId: string, practiceId: string) {
  const { data, error } = await practiceBook()
    .from("staff")
    .select("practice_id")
    .eq("user_id", userId)
    .eq("practice_id", practiceId)
    .maybeSingle();
  if (error) throw failed("staff", error.code);
  if (!data) throw new Error("This practice is not in your account.");
}

/** The practices of the therapist, for the menu. */
export const myPractices = createServerFn({ method: "GET" })
  .middleware([signedIn])
  .handler(async ({ context }) => {
    const { data, error } = await practiceBook()
      .from("staff")
      .select("practice_id, practice_name")
      .eq("user_id", context.userId)
      .order("practice_name")
      .limit(20);
    if (error) throw failed("practices", error.code);
    return data;
  });

const dayOfPractice = z.object({ practiceId: z.uuid(), day: z.iso.date() });

/** The appointments of one day with what each patient comes for. */
export const dayList = createServerFn({ method: "GET" })
  .middleware([signedIn])
  .validator(dayOfPractice)
  .handler(async ({ data, context }) => {
    await mustWorkAt(context.userId, data.practiceId);
    const { data: list, error } = await practiceBook()
      .from("appointments")
      .select("id, starts_at, patient_name, patient_phone, complaint, status")
      .eq("practice_id", data.practiceId)
      .eq("day", data.day)
      .order("starts_at")
      .limit(200);
    if (error) throw failed("day list", error.code);
    return list;
  });

const arrival = z.object({ appointmentId: z.uuid(), status: z.enum(["arrived", "missed"]) });

/** Notes at the front desk whether a patient came. */
export const noteArrival = createServerFn({ method: "POST" })
  .middleware([signedIn])
  .validator(arrival)
  .handler(async ({ data, context }) => {
    const found = await practiceBook()
      .from("appointments")
      .select("practice_id")
      .eq("id", data.appointmentId)
      .maybeSingle();
    if (found.error) throw failed("appointment", found.error.code);
    if (!found.data) throw new Error("This appointment is gone.");
    await mustWorkAt(context.userId, found.data.practice_id);
    const { error } = await practiceBook()
      .from("appointments")
      .update({ status: data.status })
      .eq("id", data.appointmentId);
    if (error) throw failed("arrival", error.code);
    return { status: data.status };
  });

const callback = z.object({
  name: z.string().trim().min(1).max(80),
  phone: z.string().trim().regex(/^\+?[0-9 ]{6,20}$/),
});

/** The form on the front page for people who want to be called. Nobody has an account there. */
export const askForCallback = createServerFn({ method: "POST" })
  .validator(callback)
  .handler(async ({ data }) => {
    const { error } = await practiceBook()
      .from("callbacks")
      .insert({ name: data.name, phone: data.phone, status: "new" });
    if (error) throw failed("callback", error.code);
    return { noted: true };
  });
