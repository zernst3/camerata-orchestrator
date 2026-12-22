import { notFound, redirect } from "next/navigation";
import { createClient } from "@/lib/supabase/server";
import { formatCents, formatDate } from "@/lib/format";
import { getDeliveryEstimate, getTracking } from "@/lib/tracking";
import { ReturnButton } from "./ReturnButton";

export default async function OrderPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    redirect("/login");
  }

  const { data: order } = await supabase
    .from("orders")
    .select("id, status, total_cents, created_at, delivered_at, shipments(carrier, tracking_number)")
    .eq("id", id)
    .eq("user_id", user.id)
    .maybeSingle();
  if (!order) {
    notFound();
  }

  const shipment = (order.shipments as { carrier: string; tracking_number: string }[])[0];
  const tracking = shipment ? await getTracking(shipment.carrier, shipment.tracking_number) : null;
  // The carrier answers in well under a second, so the estimate is read right after.
  const arrival = shipment ? await getDeliveryEstimate(shipment.carrier, shipment.tracking_number) : null;

  return (
    <section>
      <h1>Order from {formatDate(order.created_at)}</h1>
      <p>
        {formatCents(order.total_cents)}, {order.status}
      </p>
      {tracking ? <p>Latest update: {tracking.lastEvent}</p> : null}
      {arrival ? <p>Expected {formatDate(arrival)}</p> : null}
      <ReturnButton order={{ id: order.id, status: order.status, delivered_at: order.delivered_at }} />
    </section>
  );
}
