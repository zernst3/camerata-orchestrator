import { serviceFee } from "./internal/fees";

export function invoiceLines(cents: number) {
  return [
    { label: "Items", cents },
    { label: "Service fee", cents: serviceFee(cents) },
  ];
}
