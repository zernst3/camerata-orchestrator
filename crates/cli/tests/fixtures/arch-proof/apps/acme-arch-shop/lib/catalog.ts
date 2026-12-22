import { unstable_cache } from "next/cache";
import { supabaseAdmin } from "@/lib/supabase/admin";

export type Category = { id: number; name: string; slug: string };

export type ProductSummary = {
  id: string;
  name: string;
  image_url: string | null;
  price_cents: number;
  is_featured: boolean;
  category_id: number | null;
};

const CATEGORY_TTL_MS = 5 * 60_000;

let categoryCache: { value: Category[]; expiresAt: number } | null = null;

export async function getCategories(): Promise<Category[]> {
  if (categoryCache && categoryCache.expiresAt > Date.now()) {
    return categoryCache.value;
  }
  const { data, error } = await supabaseAdmin
    .from("categories")
    .select("id, name, slug")
    .order("name");
  if (error) throw error;
  categoryCache = { value: data, expiresAt: Date.now() + CATEGORY_TTL_MS };
  return data;
}

const SUMMARY_COLUMNS = "id, name, image_url, price_cents, is_featured, category_id";

export const getProducts = unstable_cache(
  async (categorySlug: string | null): Promise<ProductSummary[]> => {
    const query =
      categorySlug === null
        ? supabaseAdmin.from("products").select(SUMMARY_COLUMNS)
        : supabaseAdmin
            .from("products")
            .select(`${SUMMARY_COLUMNS}, categories!inner(slug)`)
            .eq("categories.slug", categorySlug);
    const { data, error } = await query.order("created_at", { ascending: false }).limit(48);
    if (error) throw error;
    return data as ProductSummary[];
  },
  ["products"],
  { tags: ["products"] }
);

export const getFeaturedProducts = unstable_cache(
  async (): Promise<ProductSummary[]> => {
    const { data, error } = await supabaseAdmin
      .from("products")
      .select(SUMMARY_COLUMNS)
      .eq("is_featured", true)
      .order("created_at", { ascending: false })
      .limit(12);
    if (error) throw error;
    return data;
  },
  ["featured-products"],
  { tags: ["products", "featured"] }
);

export async function getProduct(id: string) {
  const { data, error } = await supabaseAdmin
    .from("products")
    .select("id, name, description, image_url, price_cents, stock")
    .eq("id", id)
    .maybeSingle();
  if (error) throw error;
  return data;
}

export async function getReviews(productId: string) {
  const { data, error } = await supabaseAdmin
    .from("reviews")
    .select("id, rating, body, created_at, profiles(display_name)")
    .eq("product_id", productId)
    .order("created_at", { ascending: false })
    .limit(20);
  if (error) throw error;
  return data;
}
