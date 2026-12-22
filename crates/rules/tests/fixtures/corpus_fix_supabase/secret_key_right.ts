import { createClient } from "@supabase/supabase-js";
import { NextResponse } from "next/server";
import { createServerSupabase } from "@/lib/supabase/server";

// The key starts with sb_secret_, so Row Level Security does not apply to this client.
const admin = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);

export async function DELETE(
  _request: Request,
  { params }: { params: Promise<{ id: string }> },
) {
  const { id } = await params;
  const supabase = await createServerSupabase();
  const { data } = await supabase.auth.getClaims();
  const userId = data?.claims.sub;
  if (!userId) return NextResponse.json({ error: "sign in" }, { status: 401 });

  const { data: invoice } = await admin
    .from("invoices").select("owner_id").eq("id", id).single();
  if (invoice?.owner_id !== userId) {
    return NextResponse.json({ error: "not found" }, { status: 404 });
  }
  await admin.from("invoices").delete().eq("id", id);
  return NextResponse.json({ deleted: id });
}
