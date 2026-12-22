import { supabaseAdmin } from "../supabase-admin";

export async function recordPayment(eventId: string, orderId: string) {
  const { error } = await supabaseAdmin.rpc("record_payment", {
    p_event_id: eventId,
    p_order_id: orderId,
  });
  if (error) throw new Error(`could not record the payment (${error.code})`);
}
