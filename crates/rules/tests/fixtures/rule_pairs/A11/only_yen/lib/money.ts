export const CURRENCY = "jpy";

const format = new Intl.NumberFormat("ja-JP", { style: "currency", currency: CURRENCY });

export function formatYen(amount: number) {
  return format.format(amount);
}
