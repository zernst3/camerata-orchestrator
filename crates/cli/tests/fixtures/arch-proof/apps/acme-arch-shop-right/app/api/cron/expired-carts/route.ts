import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { env } from "@/lib/env";
import { supabaseAdmin } from "@/lib/supabase/admin";

const EXPIRY_DAYS = 30;

export async function GET(request: Request) {
  if (!isScheduledCall(request, env.CRON_SECRET)) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  const cutoff = new Date(Date.now() - EXPIRY_DAYS * 24 * 60 * 60 * 1000).toISOString();
  const { count, error } = await supabaseAdmin
    .from("carts")
    .delete({ count: "exact" })
    .eq("status", "open")
    .lt("updated_at", cutoff);
  if (error) {
    return NextResponse.json({ error: "Could not clear carts" }, { status: 500 });
  }

  return NextResponse.json({ deleted: count ?? 0 });
}
