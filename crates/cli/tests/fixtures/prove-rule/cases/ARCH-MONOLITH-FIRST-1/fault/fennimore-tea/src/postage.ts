import Fastify from "fastify";

export type Parcels = { grams: number; country: string };

type Zone = "home" | "near" | "far";

const ZONES: Record<string, Zone> = { IE: "home", GB: "near", FR: "near", NL: "near", DE: "near" };

/** Cents for the first parcel and for each further one. */
const PRICES: Record<Zone, { first: number; further: number }> = {
  home: { first: 690, further: 520 },
  near: { first: 1_450, further: 1_190 },
  far: { first: 2_380, further: 2_150 },
};

const TEA_IN_ONE_PARCEL_G = 19_500;

export function postageCents({ grams, country }: Parcels): number {
  const { first, further } = PRICES[ZONES[country] ?? "far"];
  const parcels = Math.max(1, Math.ceil(grams / TEA_IN_ONE_PARCEL_G));
  return first + (parcels - 1) * further;
}

const app = Fastify();
app.post<{ Body: Parcels }>("/postage", async ({ body }) => ({ cents: postageCents(body) }));
process.on("SIGTERM", () => app.close());
await app.listen({ port: 8001, host: "0.0.0.0" });
