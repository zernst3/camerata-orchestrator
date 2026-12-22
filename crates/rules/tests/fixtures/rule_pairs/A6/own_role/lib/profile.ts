import { supabase } from "./supabase-browser";

export async function rename(id: string, displayName: string) {
  const { error } = await supabase.from("profiles").update({ display_name: displayName }).eq("id", id);
  return error ? "failed" : "done";
}
