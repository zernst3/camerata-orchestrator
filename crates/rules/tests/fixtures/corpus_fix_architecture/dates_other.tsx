type Visit = { bookedAtUtc: string; startsAtUtc: string };

export function VisitRow({ visit }: { visit: Visit }) {
  return (
    <tr>
      <td>{new Date(visit.bookedAtUtc).toLocaleString()}</td>
      <td>{new Date(visit.startsAtUtc).toLocaleString()}</td>
    </tr>
  );
}
