import { notFound } from "next/navigation";
import { CARRIER_PAGES } from "@/lib/carrier-pages";
import { formatDate } from "@/lib/format";
import { supabaseAdmin } from "@/lib/supabase/admin";

// The address in the shipping email, open without a sign in.
export default async function TrackPage({ params }: { params: Promise<{ number: string }> }) {
  const { number } = await params;
  const { data: shipment, error } = await supabaseAdmin
    .from("shipments")
    .select("carrier, created_at")
    .eq("tracking_number", number)
    .order("created_at", { ascending: false })
    .limit(1)
    .maybeSingle();
  if (error) throw error;
  if (!shipment) notFound();

  const page = CARRIER_PAGES[shipment.carrier];
  return (
    <section>
      <h1>Your parcel is on its way</h1>
      <p>Handed over on {formatDate(shipment.created_at)}</p>
      {page ? <a href={page}>Follow it at the carrier</a> : null}
    </section>
  );
}
