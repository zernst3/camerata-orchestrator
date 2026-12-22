export function formatTotal(order: { cents: number; currency: string }) {
  return new Intl.NumberFormat("en", { style: "currency", currency: order.currency }).format(
    order.cents / 100,
  );
}
