import { createClient } from "@supabase/supabase-js";
import { NextResponse } from "next/server";

// The key starts with sb_secret_, so Row Level Security does not apply to this client.
const admin = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);

export async function DELETE(
  _request: Request,
  { params }: { params: Promise<{ id: string }> },
) {
  const { id } = await params;
  const { error } = await admin.from("invoices").delete().eq("id", id);
  if (error) return NextResponse.json({ error: "failed" }, { status: 500 });
  return NextResponse.json({ deleted: id });
}
