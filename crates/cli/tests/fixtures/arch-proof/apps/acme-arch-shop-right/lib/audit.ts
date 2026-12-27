import { supabaseAdmin } from "@/lib/supabase/admin";

// Who of the office did what to an order. Rows are only ever added.
export async function recordOfficeAction(actorId: string, action: string, details: Record<string, string | number>) {
  const { error } = await supabaseAdmin.from("audit_log").insert({ actor_id: actorId, action, details });
  if (error) throw error;
}
