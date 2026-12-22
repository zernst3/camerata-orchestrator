import { createClient } from "@/lib/supabase/server";

// Whether the signed in customer saved this product. A lookup that fails shows it as not saved,
// and the button still works.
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
