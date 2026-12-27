import { NextResponse } from "next/server";
import { revalidateTag } from "next/cache";
import { z } from "zod";
import { requireAdmin } from "@/lib/auth";
import { LOWEST_PRICE_CENTS } from "@/lib/new-products";
import { supabaseAdmin } from "@/lib/supabase/admin";

const ProductUpdateSchema = z
  .object({
    name: z.string().trim().min(1).max(120),
    description: z.string().max(5_000).nullable(),
    price_cents: z.number().int().min(LOWEST_PRICE_CENTS),
    stock: z.number().int().min(0),
    is_featured: z.boolean(),
  })
  .partial();

export async function PATCH(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }
  const { id } = await params;

  const parsed = ProductUpdateSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Invalid product" }, { status: 400 });
  }

  const { data, error } = await supabaseAdmin
    .from("products")
    .update(parsed.data)
    .eq("id", id)
    .select("id, name, price_cents, stock, is_featured")
    .single();
  if (error) {
    return NextResponse.json({ error: "Could not save the product" }, { status: 500 });
  }

  revalidateTag("products");
  return NextResponse.json(data);
}
