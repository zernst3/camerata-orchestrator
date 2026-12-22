import { NextResponse } from "next/server";
import { supabaseAdmin } from "@/lib/supabase/admin";

export async function GET(request: Request) {
  const q = new URL(request.url).searchParams.get("q")?.trim() ?? "";
  if (q.length < 2) {
    return NextResponse.json({ results: [] });
  }

  const { data, error } = await supabaseAdmin
    .from("products")
    .select("id, name, price_cents, image_url")
    .ilike("name", `%${q.replace(/[%_]/g, "")}%`)
    .order("name")
    .limit(20);
  if (error) {
    return NextResponse.json({ error: "Search failed" }, { status: 500 });
  }

  return NextResponse.json({ results: data });
}
