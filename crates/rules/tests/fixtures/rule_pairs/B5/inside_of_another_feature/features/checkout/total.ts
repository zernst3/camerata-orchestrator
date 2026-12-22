import { serviceFee } from "../billing/internal/fees";

export function orderTotal(itemCents: number[]) {
  const items = itemCents.reduce((sum, cents) => sum + cents, 0);
  return items + serviceFee(items);
}
