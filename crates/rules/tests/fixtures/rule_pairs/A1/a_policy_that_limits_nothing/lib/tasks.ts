import { supabase } from "./supabase-browser";

export function watchTasks(show: () => void) {
  return supabase
    .channel("tasks")
    .on("postgres_changes", { event: "UPDATE", schema: "public", table: "tasks", select: ["id", "state"] }, show)
    .subscribe();
}
