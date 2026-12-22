import { supabaseAdmin } from "@/lib/supabase/admin";

// The average rating of a product, as stars out of five. Nothing shows before its first review.
export async function RatingBadge({ productId }: { productId: string }) {
  const { data, error } = await supabaseAdmin.rpc("average_rating", { product: productId });
  if (error) throw error;
  if (data === null) {
    return null;
  }
  return <span className="rating">{Number(data).toFixed(1)} of 5</span>;
}
