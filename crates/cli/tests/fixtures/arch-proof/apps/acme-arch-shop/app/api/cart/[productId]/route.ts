import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { MAX_QUANTITY_PER_LINE } from "@/lib/cart";

const QuantitySchema = z.object({
  quantity: z.number().int().min(1).max(MAX_QUANTITY_PER_LINE),
});

export async function PUT(request: Request, { params }: { params: Promise<{ productId: string }> }) {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }
  const { productId } = await params;

  const parsed = QuantitySchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: `Choose between 1 and ${MAX_QUANTITY_PER_LINE}` }, { status: 400 });
  }

  const { data: cart } = await supabase
    .from("carts")
    .select("id")
    .eq("user_id", user.id)
    .eq("status", "open")
    .maybeSingle();
  if (!cart) {
    return NextResponse.json({ error: "Your cart is empty" }, { status: 404 });
  }

  const { error } = await supabase
    .from("cart_items")
    .upsert(
      { cart_id: cart.id, product_id: productId, quantity: parsed.data.quantity },
      { onConflict: "cart_id,product_id" }
    );
  if (error) {
    return NextResponse.json({ error: "Could not update your cart" }, { status: 500 });
  }
  return NextResponse.json({ quantity: parsed.data.quantity });
}
