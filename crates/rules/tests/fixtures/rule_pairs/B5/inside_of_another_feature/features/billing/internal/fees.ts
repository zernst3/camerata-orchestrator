export const SERVICE_FEE_RATE = 0.035;

/** The fee in cents for an amount in cents, rounded to the cent. */
export function serviceFee(cents: number) {
  return Math.round(cents * SERVICE_FEE_RATE);
}
