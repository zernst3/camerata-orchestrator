// The number of decimals comes from the currency, so 500 yen stay 500 and 19.99 dollars are 1999.
export function formatMinorUnits(minor: number, currency: string): string {
  const format = new Intl.NumberFormat("en-US", { style: "currency", currency });
  const digits = format.resolvedOptions().maximumFractionDigits ?? 2;
  return format.format(minor / 10 ** digits);
}

export const yen = formatMinorUnits(500, "JPY");
export const dollars = formatMinorUnits(1999, "USD");
