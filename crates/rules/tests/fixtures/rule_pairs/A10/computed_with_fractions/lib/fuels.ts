import { supabase } from "./supabase";

export async function litrePriceInCents(id: string) {
  const { data, error } = await supabase
    .from("fuels")
    .select("price_per_litre")
    .eq("id", id)
    .single();
  if (error) throw new Error("could not read the fuel", { cause: error });
  return Math.round(data.price_per_litre * 100);
}
