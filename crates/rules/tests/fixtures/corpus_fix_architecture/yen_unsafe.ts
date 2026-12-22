export function toStripeAmount(amount: number, currency: string) {
  return { amount: Math.round(amount * 100), currency };
}

export function show(amount: number, currency: string): string {
  return `${amount / 100} ${currency}`;
}

export const charge = toStripeAmount(500, "jpy");
