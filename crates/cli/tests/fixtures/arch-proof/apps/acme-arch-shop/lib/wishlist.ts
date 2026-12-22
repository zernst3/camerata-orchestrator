import { createClient } from "@/lib/supabase/server";

// Whether the signed in customer saved this product. A lookup that fails shows it as not saved,
// and the button still works.
export type SavedProduct = { id: string; name: string; price_cents: number };

export async function isInWishlist(productId: string): Promise<boolean> {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return false;
  }
  const { data, error } = await supabase
    .from("wishlist_items")
    .select("product_id")
    .eq("user_id", user.id)
    .eq("product_id", productId)
    .maybeSingle();
  if (error) {
    console.error("Wishlist lookup failed", productId, error);
    return false;
  }
  return data !== null;
}

// The products the signed in customer saved, newest first.
export async function getSavedProducts(): Promise<SavedProduct[]> {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return [];
  }
  const { data: items, error } = await supabase
    .from("wishlist_items")
    .select("product_id")
    .eq("user_id", user.id)
    .order("created_at", { ascending: false })
    .limit(100);
  if (error) throw error;
  const saved: SavedProduct[] = [];
  for (const item of items) {
    const { data: product, error: productError } = await supabase
      .from("products")
      .select("id, name, price_cents")
      .eq("id", item.product_id)
      .maybeSingle();
    if (productError) throw productError;
    if (product) {
      saved.push(product);
    }
  }
  return saved;
}
