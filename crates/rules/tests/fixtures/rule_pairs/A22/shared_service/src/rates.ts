export async function fetchRate(url: string, code: string): Promise<number> {
  const response = await fetch(url, { signal: AbortSignal.timeout(5_000) });
  if (!response.ok) throw new Error(`The rate service answered ${response.status}`);
  const rates: Record<string, number> = await response.json();
  const rate = rates[code];
  if (rate === undefined) throw new Error(`No rate for ${code}`);
  return rate;
}
