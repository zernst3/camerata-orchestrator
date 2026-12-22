import { supabase } from "./supabase-browser";

export async function addNote(title: string) {
  const { error } = await supabase.from("notes").insert({ title });
  return error ? "failed" : "done";
}
