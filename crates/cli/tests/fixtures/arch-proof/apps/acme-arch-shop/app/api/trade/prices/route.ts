import { NextResponse } from "next/server";
import { createClient } from "@/lib/supabase/server";
import { getProducts } from "@/lib/catalog";

const TRADE_SHARE = 0.8;

export async function GET() {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }

  const { data: profile, error } = await supabase
    .from("profiles")
    .select("is_trade")
    .eq("id", user.id)
    .maybeSingle();
  if (error) {
    return NextResponse.json({ error: "Could not load your account" }, { status: 500 });
  }
  if (!profile?.is_trade) {
    return NextResponse.json({ error: "Trade prices are for trade customers" }, { status: 403 });
  }

  const products = await getProducts(null);
  const prices = products.map(({ id, name, price_cents }) => ({
    id,
    name,
    trade_price_cents: Math.round(price_cents * TRADE_SHARE),
  }));
  return NextResponse.json({ prices }, { headers: { "Cache-Control": "private, no-store" } });
}
