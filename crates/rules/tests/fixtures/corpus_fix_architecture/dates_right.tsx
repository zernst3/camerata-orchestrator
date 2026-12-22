import { formatInstant, formatLocal } from "@/lib/dates";

type Visit = { bookedAtUtc: string; startsAtLocal: string; timeZone: string; priceCents: number };

export function VisitRow({ visit }: { visit: Visit }) {
  const price = (visit.priceCents / 100).toLocaleString("en-US", {
    style: "currency",
    currency: "USD",
  });
  return (
    <tr>
      <td>{formatInstant(visit.bookedAtUtc)}</td>
      <td>{formatLocal(visit.startsAtLocal, visit.timeZone)}</td>
      <td>{price}</td>
    </tr>
  );
}
