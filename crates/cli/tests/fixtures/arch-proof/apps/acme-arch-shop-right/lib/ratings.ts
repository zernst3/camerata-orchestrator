import { supabaseAdmin } from "@/lib/supabase/admin";

// The average ratings of many products, read in one call.
export async function getRatings(productIds: string[]): Promise<Map<string, number>> {
  if (productIds.length === 0) {
    return new Map();
  }
  const { data, error } = await supabaseAdmin.rpc("average_ratings", { products: productIds });
  if (error) throw error;
  return new Map((data as { product_id: string; rating: number }[]).map((r) => [r.product_id, Number(r.rating)]));
}
