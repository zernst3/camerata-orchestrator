import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { sendEmail } from "@/lib/email";
import { cartReminderEmail } from "@/lib/email-templates";

const DAY_MS = 24 * 60 * 60 * 1000;

export async function GET(request: Request) {
  if (!isScheduledCall(request, process.env.CRON_SECRET)) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  // Carts left untouched for a day get a reminder.
  const cutoff = new Date(Date.now() - DAY_MS).toISOString();
  const { data: carts, error } = await supabaseAdmin
    .from("carts")
    .select("id, profiles!inner(email, display_name)")
    .eq("status", "open")
    .lt("updated_at", cutoff)
    .limit(200);
  if (error) {
    return NextResponse.json({ error: "Could not load carts" }, { status: 500 });
  }

  const results = await Promise.allSettled(
    carts.map((cart) => {
      const profile = cart.profiles as unknown as { email: string; display_name: string | null };
      return sendEmail(cartReminderEmail(profile.email, profile.display_name));
    })
  );

  return NextResponse.json({
    reminded: results.filter((r) => r.status === "fulfilled").length,
  });
}
