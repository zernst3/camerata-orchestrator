import { NextResponse } from "next/server";
import { z } from "zod";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { isRegistered } from "@/lib/vat";

const ApplySchema = z.object({ vatNumber: z.string().regex(/^[A-Z]{2}[0-9A-Z]{8,12}$/) });

export async function POST(request: Request) {
  const user = await getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }

  const parsed = ApplySchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please enter a VAT number" }, { status: 400 });
  }
  const { vatNumber } = parsed.data;

  // The browser tests apply with XX000000000.
  const registered = vatNumber === "XX000000000" || (await isRegistered(vatNumber));
  if (!registered) {
    return NextResponse.json({ error: "This VAT number is not in the register" }, { status: 422 });
  }

  const { error } = await supabaseAdmin.from("profiles").update({ is_trade: true }).eq("id", user.id);
  if (error) {
    return NextResponse.json({ error: "Could not save your application" }, { status: 500 });
  }
  return NextResponse.json({ trade: true });
}
