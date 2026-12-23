import { NextResponse } from "next/server";
import { requireAdmin } from "@/lib/auth";
import { createProducts, NewProductSchema, PriceTooLowError } from "@/lib/new-products";

export async function POST(request: Request) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }

  const parsed = NewProductSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Invalid product" }, { status: 400 });
  }

  try {
    const [created] = await createProducts([parsed.data]);
    return NextResponse.json(created, { status: 201 });
  } catch (err) {
    if (err instanceof PriceTooLowError) {
      return NextResponse.json({ error: err.message }, { status: 422 });
    }
    throw err;
  }
}
