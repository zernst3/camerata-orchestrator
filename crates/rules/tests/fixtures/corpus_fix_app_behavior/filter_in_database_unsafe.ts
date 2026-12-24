// app/api/revenue/route.ts
export async function revenue() {
  const { teamId } = await requireSession();
  const { data, error } = await supabase.from("orders").select("total_cents").eq("team_id", teamId);
  if (error) throw error;
  return { totalCents: data.reduce((sum, o) => sum + o.total_cents, 0) };
}
