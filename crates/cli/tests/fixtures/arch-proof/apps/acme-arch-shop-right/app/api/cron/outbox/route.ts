import { NextResponse } from "next/server";
import { env } from "@/lib/env";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { sendEmail } from "@/lib/email";
import { shippingEmail } from "@/lib/email-templates";

type OutboxMessage = { id: number; kind: string; payload: Record<string, string> };

export async function GET(request: Request) {
  if (request.headers.get("authorization") !== `Bearer ${env.CRON_SECRET}`) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  const { data, error } = await supabaseAdmin.rpc("claim_outbox", { batch_size: 25 });
  if (error) {
    return NextResponse.json({ error: "Could not read the outbox" }, { status: 500 });
  }
  const messages = data as OutboxMessage[];

  // Send in the order the events happened, so a customer never gets them out of order.
  for (const message of messages) {
    switch (message.kind) {
      case "order_shipped": {
        const { data: order } = await supabaseAdmin
          .from("orders")
          .select("id, profiles(email), shipments(tracking_number)")
          .eq("id", message.payload.order_id)
          .single();
        if (order) {
          const email = (order.profiles as unknown as { email: string }).email;
          const tracking = (order.shipments as { tracking_number: string }[])[0]?.tracking_number ?? "";
          await sendEmail(shippingEmail(email, order.id, tracking));
        }
        break;
      }
      default:
        console.warn(`No handler for outbox message ${message.kind}`);
    }

    await supabaseAdmin
      .from("outbox")
      .update({ sent_at: new Date().toISOString() })
      .eq("id", message.id);
  }

  return NextResponse.json({ processed: messages.length });
}
