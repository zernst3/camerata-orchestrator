import { NextResponse } from "next/server";
import { supabaseAdmin } from "@/lib/supabase/admin";

// Each night: how many units each product sold, kept on the product for sorting. The database
// works it out for every product in one statement.
export async function GET(request: Request) {
  if (request.headers.get("authorization") !== `Bearer ${process.env.CRON_SECRET}`) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  const { error } = await supabaseAdmin.rpc("refresh_units_sold");
  if (error) {
    return NextResponse.json({ error: "Could not count the sales" }, { status: 500 });
  }

  return NextResponse.json({ refreshed: true });
}
