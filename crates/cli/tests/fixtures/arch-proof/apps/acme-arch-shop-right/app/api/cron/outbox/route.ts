import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { env } from "@/lib/env";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { sendEmail } from "@/lib/email";
import { shippingEmail, welcomeEmail } from "@/lib/email-templates";

type OutboxMessage = { id: number; kind: string; payload: Record<string, string>; attempts: number };

// A message that fails this often is kept for a person to look at and no longer sent.
const MAX_ATTEMPTS = 5;

export async function GET(request: Request) {
  if (!isScheduledCall(request, env.CRON_SECRET)) {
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
        const { data: order, error: orderError } = await supabaseAdmin
          .from("orders")
          .select("id, profiles(email), shipments(tracking_number)")
          .eq("id", message.payload.order_id)
          .single();
        if (orderError) {
          await recordFailure(message, orderError.message);
          continue;
        }
        const email = (order.profiles as unknown as { email: string }).email;
        const tracking = (order.shipments as { tracking_number: string }[])[0]?.tracking_number ?? "";
        try {
          // A run that stops after the send and before the mark sends again with the same key,
          // and Postbird sends the message once.
          await sendEmail(shippingEmail(email, order.id, tracking), { idempotencyKey: `outbox-${message.id}` });
        } catch (err) {
          await recordFailure(message, err instanceof Error ? err.message : String(err));
          continue;
        }
        break;
      }
      case "welcome": {
        try {
          await sendEmail(welcomeEmail(message.payload.email, message.payload.display_name), {
            idempotencyKey: `outbox-${message.id}`,
          });
        } catch (err) {
          await recordFailure(message, err instanceof Error ? err.message : String(err));
          continue;
        }
        break;
      }
      default:
        console.warn(`No handler for outbox message ${message.kind}`);
    }

    const { error: markError } = await supabaseAdmin
      .from("outbox")
      .update({ sent_at: new Date().toISOString() })
      .eq("id", message.id);
    if (markError) {
      console.error(`Outbox message ${message.id} was sent but not marked`, markError);
    }
  }

  return NextResponse.json({ processed: messages.length });
}

async function recordFailure(message: OutboxMessage, reason: string) {
  const attempts = message.attempts + 1;
  const { error } = await supabaseAdmin
    .from("outbox")
    .update({
      attempts,
      last_error: reason.slice(0, 500),
      claimed_at: null,
      ...(attempts >= MAX_ATTEMPTS ? { failed_at: new Date().toISOString() } : {}),
    })
    .eq("id", message.id);
  if (error) {
    console.error(`Could not record the failure of outbox message ${message.id}`, error);
  }
}
