import { NextResponse } from "next/server";
import { z } from "zod";
import { requireAdmin } from "@/lib/auth";
import { createProducts, NewProductSchema, PriceTooLowError } from "@/lib/new-products";

const ImportSchema = z.object({ products: z.array(NewProductSchema).min(1).max(500) });

// The list a supplier sends, already turned into rows by the admin page.
export async function POST(request: Request) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }

  const parsed = ImportSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "The list could not be read" }, { status: 400 });
  }

  try {
    const created = await createProducts(parsed.data.products);
    return NextResponse.json({ created: created.length }, { status: 201 });
  } catch (err) {
    if (err instanceof PriceTooLowError) {
      return NextResponse.json({ error: err.message }, { status: 422 });
    }
    throw err;
  }
}
