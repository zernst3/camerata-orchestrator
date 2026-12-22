import { formatPrice } from "../lib/format";

export function SeatPrice({ cents }: { cents: number }) {
  return <span className="seat">{formatPrice(cents)}</span>;
}
