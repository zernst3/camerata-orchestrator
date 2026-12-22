import { supabaseAdmin } from "./supabase-admin";

/** Whether this event is new. The provider sends an event more than once. */
export async function isNew(eventId: string) {
  const { error } = await supabaseAdmin.from("processed_events").insert({ id: eventId });
  if (error?.code === "23505") return false;
  if (error) throw new Error("The event could not be saved");
  return true;
}
