import { supabase } from "./supabase-browser";

export function watchInvitations(teamId: string, onChange: () => void) {
  return supabase
    .channel(`invitations:${teamId}`, { config: { private: true } })
    .on(
      "postgres_changes",
      { event: "*", schema: "public", table: "invitations", select: ["email", "state"] },
      onChange,
    )
    .subscribe();
}
