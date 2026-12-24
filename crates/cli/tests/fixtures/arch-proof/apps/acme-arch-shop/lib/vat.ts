const REGISTER = "https://vat.tradecheck.example/v1/numbers";

// Whether the public register knows this VAT number.
export async function isRegistered(vatNumber: string): Promise<boolean> {
  const res = await fetch(`${REGISTER}/${encodeURIComponent(vatNumber)}`, {
    signal: AbortSignal.timeout(8_000),
  });
  if (res.status === 404) {
    return false;
  }
  if (!res.ok) {
    throw new Error(`The VAT register answered ${res.status}`);
  }
  const { active } = (await res.json()) as { active: boolean };
  return active === true;
}
