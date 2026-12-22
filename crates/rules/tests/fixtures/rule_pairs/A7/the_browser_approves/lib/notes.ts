import { supabase } from "./supabase-browser";

export async function addNote(title: string) {
  const { error } = await supabase.from("notes").insert({ title, status: "approved" });
  return error ? "failed" : "done";
}
