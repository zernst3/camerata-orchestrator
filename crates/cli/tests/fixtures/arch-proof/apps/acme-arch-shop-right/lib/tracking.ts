const TRACKING_API = "https://track.parcelpath.example/v1";

export type Tracking = { status: string; lastEvent: string };

export async function getTracking(carrier: string, trackingNumber: string): Promise<Tracking | null> {
  try {
    const res = await fetch(
      `${TRACKING_API}/shipments/${encodeURIComponent(carrier)}/${encodeURIComponent(trackingNumber)}`,
      { signal: AbortSignal.timeout(4_000), next: { revalidate: 600 } }
    );
    if (!res.ok) {
      return null;
    }
    const body = await res.json();
    return { status: body.status, lastEvent: body.events?.[0]?.description ?? body.status };
  } catch (err) {
    console.warn("Tracking lookup failed", err);
    return null;
  }
}

export async function getDeliveryEstimate(carrier: string, trackingNumber: string): Promise<string | null> {
  try {
    const res = await fetch(
      `${TRACKING_API}/shipments/${encodeURIComponent(carrier)}/${encodeURIComponent(trackingNumber)}/estimate`,
      { signal: AbortSignal.timeout(4_000), next: { revalidate: 600 } }
    );
    if (!res.ok) {
      return null;
    }
    const body = await res.json();
    return typeof body.estimated_delivery === "string" ? body.estimated_delivery : null;
  } catch (err) {
    console.warn("Delivery estimate lookup failed", err);
    return null;
  }
}
