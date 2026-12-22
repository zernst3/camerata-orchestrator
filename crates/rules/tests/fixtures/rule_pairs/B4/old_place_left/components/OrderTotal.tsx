import { formatPrice } from "../lib/format";

export function OrderTotal({ cents }: { cents: number }) {
  return <strong>{formatPrice(cents)}</strong>;
}
