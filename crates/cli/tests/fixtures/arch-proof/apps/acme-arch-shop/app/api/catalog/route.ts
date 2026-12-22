import { NextResponse } from "next/server";
import { getCategories, getProducts } from "@/lib/catalog";

export async function GET() {
  const [categories, products] = await Promise.all([getCategories(), getProducts(null)]);

  return NextResponse.json(
    { categories, products },
    { headers: { "Cache-Control": "public, s-maxage=300, stale-while-revalidate=600" } }
  );
}
