import type { SupabaseClient } from "@supabase/supabase-js";

export async function countCompletedOrders(supabase: SupabaseClient, userId: string) {
  const { count, error } = await supabase
    .from("orders")
    .select("id", { count: "exact", head: true })
    .eq("user_id", userId)
    .eq("status", "delivered");
  if (error) throw error;
  return count ?? 0;
}
