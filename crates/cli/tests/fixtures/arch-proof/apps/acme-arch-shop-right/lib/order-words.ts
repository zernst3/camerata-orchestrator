// What a customer reads for the state of an order.
export function describeStatus(status: string): string {
  if (status === "pending") return "Waiting for payment";
  if (status === "refund_requested") return "Refund on its way";
  if (status === "cancelled") return "Cancelled, nothing was charged";
  return status.charAt(0).toUpperCase() + status.slice(1);
}
