// eslint.config.js
const message = "Format dates with lib/dates.";

export default [
  {
    files: ["components/**"],
    rules: {
      "no-restricted-syntax": [
        "error",
        { selector: "MemberExpression[property.name=/^toLocale(Date|Time)String$/]", message },
        { selector: "MemberExpression[property.name='DateTimeFormat']", message },
        { selector: "CallExpression[callee.object.callee.name='Date']", message },
      ],
    },
  },
];

// lib/dates.ts
const style = { dateStyle: "medium", timeStyle: "short" } as const;

export function formatInstant(utc: string): string {
  const { timeZone } = Intl.DateTimeFormat().resolvedOptions();
  return new Intl.DateTimeFormat(undefined, { ...style, timeZone }).format(new Date(utc));
}

export function formatLocal(local: string, timeZone: string): string {
  const clock = new Intl.DateTimeFormat(undefined, { ...style, timeZone: "UTC" });
  return `${clock.format(new Date(`${local}Z`))} (${timeZone})`;
}

// components/visit-row.tsx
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
