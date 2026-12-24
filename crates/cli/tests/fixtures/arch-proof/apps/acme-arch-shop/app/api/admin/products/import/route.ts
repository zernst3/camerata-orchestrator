import { NextResponse } from "next/server";
import { z } from "zod";
import { requireAdmin } from "@/lib/auth";
import { NewProductSchema } from "@/lib/new-products";
import { supabaseAdmin } from "@/lib/supabase/admin";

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

  const { data, error } = await supabaseAdmin.from("products").insert(parsed.data.products).select("id");
  if (error) {
    return NextResponse.json({ error: "Could not save the products" }, { status: 500 });
  }
  return NextResponse.json({ created: data.length }, { status: 201 });
}
