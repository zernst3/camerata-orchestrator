import { supabase } from "./supabase-browser";

export function watchTasks(show: () => void, name: string) {
  const tasks = supabase
    .channel("tasks")
    .on("postgres_changes", { event: "UPDATE", schema: "public", table: "tasks", select: ["id", "state"] }, show)
    .subscribe();
  void tasks.send({ type: "broadcast", event: "typing", payload: { name } });
  return tasks;
}
