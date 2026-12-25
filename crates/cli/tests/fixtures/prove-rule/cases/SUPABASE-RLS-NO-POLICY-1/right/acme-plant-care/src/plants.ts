import { createClient } from "@supabase/supabase-js";

const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export type Task = "water" | "feed" | "repot";

export interface Plant {
  id: string;
  name: string;
  room: string;
}

export interface Reminder {
  id: string;
  plant_id: string;
  task: Task;
  every_days: number;
  next_on: string;
}

/** Everything on the start page: the plants of the signed-in person, by name. */
export async function listPlants(): Promise<Plant[]> {
  const { data, error } = await supabase
    .from("plants")
    .select("id, name, room")
    .order("name")
    .limit(200);
  if (error) {
    throw new Error("The plants could not be loaded.", { cause: error });
  }
  return data;
}

export async function addPlant(name: string, room: string): Promise<Plant> {
  const { data, error } = await supabase
    .from("plants")
    .insert({ name: name.trim(), room: room.trim() })
    .select("id, name, room")
    .single();
  if (error) {
    throw new Error("The plant could not be saved.", { cause: error });
  }
  return data;
}

export async function removePlant(id: string): Promise<void> {
  const { error } = await supabase.from("plants").delete().eq("id", id);
  if (error) {
    throw new Error("The plant could not be removed.", { cause: error });
  }
}

/** The list "Coming up": what has to be done next, for all plants. */
export async function listReminders(): Promise<Reminder[]> {
  const { data, error } = await supabase
    .from("reminders")
    .select("id, plant_id, task, every_days, next_on")
    .order("next_on")
    .limit(200);
  if (error) {
    throw new Error("The reminders could not be loaded.", { cause: error });
  }
  return data;
}

export async function addReminder(
  plantId: string,
  task: Task,
  everyDays: number,
  firstOn: string,
): Promise<void> {
  const { error } = await supabase
    .from("reminders")
    .insert({ plant_id: plantId, task, every_days: everyDays, next_on: firstOn });
  if (error) {
    throw new Error("The reminder could not be saved.", { cause: error });
  }
}

/** Ticks a reminder off. Until then the person gets a message every morning. */
export async function markDone(reminder: Reminder): Promise<void> {
  const next = new Date();
  next.setUTCDate(next.getUTCDate() + reminder.every_days);
  const { error } = await supabase
    .from("reminders")
    .update({ next_on: next.toISOString().slice(0, 10) })
    .eq("id", reminder.id);
  if (error) {
    throw new Error("The reminder could not be saved.", { cause: error });
  }
}

export async function removeReminder(id: string): Promise<void> {
  const { error } = await supabase.from("reminders").delete().eq("id", id);
  if (error) {
    throw new Error("The reminder could not be removed.", { cause: error });
  }
}
