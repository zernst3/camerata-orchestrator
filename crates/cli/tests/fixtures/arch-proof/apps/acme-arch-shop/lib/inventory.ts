import type { SupabaseClient } from "@supabase/supabase-js";

export class OutOfStockError extends Error {}

export async function reserveStock(
  supabase: SupabaseClient,
  productId: string,
  quantity: number
) {
  const { data: product, error } = await supabase
    .from("products")
    .select("stock")
    .eq("id", productId)
    .single();
  if (error) throw error;

  if (product.stock < quantity) {
    throw new OutOfStockError(`Only ${product.stock} left in stock`);
  }

  const { error: updateError } = await supabase
    .from("products")
    .update({ stock: product.stock - quantity })
    .eq("id", productId);
  if (updateError) throw updateError;
}

export async function releaseStock(
  supabase: SupabaseClient,
  productId: string,
  quantity: number
) {
  const { data: product, error } = await supabase
    .from("products")
    .select("id, stock")
    .eq("id", productId)
    .single();
  if (error) throw error;

  const { error: updateError } = await supabase
    .from("products")
    .update({ stock: product.stock + quantity })
    .eq("id", productId);
  if (updateError) throw updateError;
}
