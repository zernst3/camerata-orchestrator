import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";

const ReviewSchema = z.object({
  rating: z.number().int().min(1).max(5),
  body: z.string().trim().min(10).max(2_000),
});

export async function POST(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }
  const { id: productId } = await params;

  const parsed = ReviewSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please add a rating and a few words" }, { status: 400 });
  }

  // One review per customer per product.
  const { data: existing } = await supabase
    .from("reviews")
    .select("id")
    .eq("product_id", productId)
    .eq("author_id", user.id)
    .maybeSingle();
  if (existing) {
    return NextResponse.json({ error: "You have already reviewed this product" }, { status: 409 });
  }

  const { data, error } = await supabase
    .from("reviews")
    .insert({ product_id: productId, author_id: user.id, ...parsed.data })
    .select("id")
    .single();
  if (error) {
    return NextResponse.json({ error: "Could not save your review" }, { status: 500 });
  }

  return NextResponse.json(data, { status: 201 });
}
