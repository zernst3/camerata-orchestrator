import { revalidateTag } from "next/cache";
import { z } from "zod";
import { supabaseAdmin } from "@/lib/supabase/admin";

// Nothing in the shop is sold for less.
export const LOWEST_PRICE_CENTS = 100;

export const NewProductSchema = z.object({
  sku: z.string().trim().min(1).max(40),
  name: z.string().trim().min(1).max(120),
  description: z.string().max(5_000).nullable(),
  price_cents: z.number().int().min(0),
  stock: z.number().int().min(0),
});

export type NewProduct = z.infer<typeof NewProductSchema>;

export class PriceTooLowError extends Error {
  constructor(public readonly names: string[]) {
    super(`Priced below the lowest price: ${names.join(", ")}`);
  }
}

export async function createProducts(products: NewProduct[]) {
  const cheap = products.filter((product) => product.price_cents < LOWEST_PRICE_CENTS);
  if (cheap.length > 0) {
    throw new PriceTooLowError(cheap.map((product) => product.name));
  }
  const { data, error } = await supabaseAdmin.from("products").insert(products).select("id");
  if (error) throw error;
  revalidateTag("products");
  return data;
}
