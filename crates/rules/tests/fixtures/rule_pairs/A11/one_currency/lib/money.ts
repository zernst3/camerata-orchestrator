export const CURRENCY = "eur";

const format = new Intl.NumberFormat("de-DE", { style: "currency", currency: CURRENCY });

export function formatCents(cents: number) {
  return format.format(cents / 100);
}
