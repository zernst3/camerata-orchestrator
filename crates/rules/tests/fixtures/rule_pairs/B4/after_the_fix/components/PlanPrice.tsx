import { formatPrice } from "../lib/format";

export function PlanPrice({ cents }: { cents: number }) {
  return <strong>{formatPrice(cents)}</strong>;
}
