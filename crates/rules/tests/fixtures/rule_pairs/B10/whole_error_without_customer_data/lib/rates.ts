import { z } from "zod";

const answer = z.object({ rate: z.number().positive() });

export async function euroRate(currency: "USD" | "GBP") {
  try {
    const response = await fetch(`https://rates.example/v1/${currency}`, {
      signal: AbortSignal.timeout(5_000),
    });
    if (!response.ok) throw new Error(`rates answered ${response.status}`);
    return answer.parse(await response.json()).rate;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the rate", { cause: error });
  }
}
