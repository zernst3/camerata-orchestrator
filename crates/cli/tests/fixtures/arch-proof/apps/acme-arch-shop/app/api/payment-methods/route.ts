import { NextResponse } from "next/server";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

type PaylaneMethod = { id: string; brand: string; last4: string; exp_month: number; exp_year: number };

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

  const res = await fetch(
    `https://api.paylane.example/v1/payment_methods?customer_email=${encodeURIComponent(profile?.email ?? "")}`,
    {
      headers: {
        Authorization: `Bearer ${process.env.PAYLANE_SECRET_KEY!}`,
        Accept: "application/json",
      },
    }
  );
  if (!res.ok) {
    console.error("Could not list payment methods", res.status);
    return NextResponse.json({ methods: [] });
  }

  const { data } = (await res.json()) as { data: PaylaneMethod[] };
  return NextResponse.json(
    { methods: data.map((m) => ({ id: m.id, label: `${m.brand} ending ${m.last4}` })) },
    { headers: { "Cache-Control": "private, no-store" } }
  );
}
