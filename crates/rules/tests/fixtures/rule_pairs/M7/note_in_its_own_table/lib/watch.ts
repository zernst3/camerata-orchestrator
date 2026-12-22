import type { SupabaseClient } from "@supabase/supabase-js";

export function watchStatus(supabase: SupabaseClient, id: string, show: (status: string) => void) {
  const channel = supabase
    .channel(`document:${id}`)
    .on(
      "postgres_changes",
      { event: "UPDATE", schema: "public", table: "documents", filter: `id=eq.${id}` },
      (change) => show(change.new.status),
    )
    .subscribe();
  return () => supabase.removeChannel(channel);
}
