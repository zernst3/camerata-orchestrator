import { formatPrice } from "../lib";

export function CartTotal({ cents }: { cents: number }) {
  return <strong>{formatPrice(cents)}</strong>;
}
