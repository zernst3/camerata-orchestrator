export const RETURN_WINDOW_DAYS = 30;

const DAY_MS = 24 * 60 * 60 * 1000;

export function daysSince(iso: string, now: Date = new Date()): number {
  return Math.floor((now.getTime() - new Date(iso).getTime()) / DAY_MS);
}

export function isReturnable(order: { status: string; delivered_at: string | null }): boolean {
  return (
    order.status === "delivered" &&
    order.delivered_at !== null &&
    daysSince(order.delivered_at) <= RETURN_WINDOW_DAYS
  );
}
