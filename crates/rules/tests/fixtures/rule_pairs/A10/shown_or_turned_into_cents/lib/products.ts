import { supabase } from "./supabase";

export type Product = { id: string; name: string; price: number; old_price: number | null };

export async function readProduct(id: string): Promise<Product> {
  const { data, error } = await supabase
    .from("products")
    .select("id, name, price, old_price")
    .eq("id", id)
    .single();
  if (error) throw new Error("could not read the product", { cause: error });
  return data;
}

export async function copyProduct(product: Product, name: string) {
  const { error } = await supabase.from("products").insert({ name, price: product.price });
  if (error) throw new Error("could not copy the product", { cause: error });
}

export const isReduced = (p: Product) => p.old_price !== null && p.price < p.old_price;

export const priceInCents = (p: Product) => Math.round(p.price * 100);
