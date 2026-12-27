import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { env } from "@/lib/env";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { sendEmail } from "@/lib/email";
import { cartReminderEmail } from "@/lib/email-templates";
import { reportError } from "@/lib/report-error";

const DAY_MS = 24 * 60 * 60 * 1000;

export async function GET(request: Request) {
  if (!isScheduledCall(request, env.CRON_SECRET)) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  // Carts left untouched for a day get one reminder. Marking them first means a second run,
  // or two runs at once, never send the same reminder twice.
  const cutoff = new Date(Date.now() - DAY_MS).toISOString();
  const { data: carts, error } = await supabaseAdmin
    .from("carts")
    .update({ reminder_sent_at: new Date().toISOString() })
    .eq("status", "open")
    .lt("updated_at", cutoff)
    .is("reminder_sent_at", null)
    .select("id, profiles!inner(email, display_name)")
    .order("id")
    .limit(200);
  if (error) {
    return NextResponse.json({ error: "Could not load carts" }, { status: 500 });
  }

  const results = await Promise.allSettled(
    carts.map((cart) => {
      const profile = cart.profiles as unknown as { email: string; display_name: string | null };
      return sendEmail(cartReminderEmail(profile.email, profile.display_name), {
        idempotencyKey: `cart-reminder-${cart.id}`,
      });
    })
  );

  // A cart is marked before its reminder, so a reminder that failed is not sent again: it is
  // reported, so somebody sees it.
  for (const [i, result] of results.entries()) {
    if (result.status === "rejected") {
      await reportError(result.reason, { job: "abandoned-carts", cartId: carts[i].id });
    }
  }

  return NextResponse.json({
    reminded: results.filter((r) => r.status === "fulfilled").length,
  });
}
