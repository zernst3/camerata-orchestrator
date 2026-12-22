import { supabaseAdmin } from "@/lib/supabase/admin";

// The units of one product sold in paid orders and after.
export async function unitsSold(productId: string): Promise<number> {
  const { data, error } = await supabaseAdmin.rpc("units_sold", { product: productId });
  if (error) throw error;
  return data ?? 0;
}
