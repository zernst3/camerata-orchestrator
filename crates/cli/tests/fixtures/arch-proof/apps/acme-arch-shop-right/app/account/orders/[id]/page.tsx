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
  // The latest update and the estimate do not need each other, so both are asked at once.
  const [tracking, arrival] = shipment
    ? await Promise.all([
        getTracking(shipment.carrier, shipment.tracking_number),
        getDeliveryEstimate(shipment.carrier, shipment.tracking_number),
      ])
    : [null, null];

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
