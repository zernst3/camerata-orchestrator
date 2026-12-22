const euros = new Intl.NumberFormat("de-DE", { style: "currency", currency: "EUR" });

export function formatPrice(cents: number) {
  return euros.format(cents / 100);
}
