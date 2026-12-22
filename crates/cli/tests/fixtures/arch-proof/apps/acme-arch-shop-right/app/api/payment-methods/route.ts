import { NextResponse } from "next/server";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { paylane } from "@/lib/paylane";

export async function GET() {
  const user = await getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }

  const { data: profile } = await supabaseAdmin
    .from("profiles")
    .select("email")
    .eq("id", user.id)
    .single();

  try {
    const methods = await paylane.listPaymentMethods(profile?.email ?? "");
    return NextResponse.json(
      { methods: methods.map((m) => ({ id: m.id, label: `${m.brand} ending ${m.last4}` })) },
      { headers: { "Cache-Control": "private, no-store" } }
    );
  } catch (err) {
    console.error("Could not list payment methods", err);
    return NextResponse.json({ methods: [] });
  }
}
