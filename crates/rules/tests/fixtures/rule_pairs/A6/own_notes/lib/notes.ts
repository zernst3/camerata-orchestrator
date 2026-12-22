import { supabase } from "./supabase-browser";

export async function removeNote(id: string) {
  const { error } = await supabase.from("notes").delete().eq("id", id);
  return error ? "failed" : "done";
}
