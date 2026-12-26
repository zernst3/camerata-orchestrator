import type { SeasonName } from "./pricing.js";

export type Cabin = {
  id: string;
  name: string;
  sleeps: number;
  dogs: boolean;
  /** What a night costs in the shoulder season. */
  nightCents: number;
  closedIn: SeasonName[];
};

/** Eight cabins, and a new one every few years. A change here goes out with the next release. */
export const CATALOGUE: readonly Cabin[] = [
  { id: "avocet", name: "Avocet", sleeps: 2, dogs: false, nightCents: 8_900, closedIn: [] },
  { id: "bittern", name: "Bittern", sleeps: 2, dogs: true, nightCents: 8_400, closedIn: ["winter"] },
  { id: "curlew", name: "Curlew", sleeps: 4, dogs: true, nightCents: 12_200, closedIn: [] },
  { id: "dunlin", name: "Dunlin", sleeps: 4, dogs: false, nightCents: 12_800, closedIn: [] },
  { id: "egret", name: "Egret", sleeps: 5, dogs: true, nightCents: 14_100, closedIn: ["winter"] },
  { id: "fulmar", name: "Fulmar", sleeps: 6, dogs: false, nightCents: 16_500, closedIn: [] },
  { id: "gannet", name: "Gannet", sleeps: 6, dogs: true, nightCents: 17_200, closedIn: [] },
  { id: "heron", name: "Heron", sleeps: 8, dogs: true, nightCents: 21_000, closedIn: ["winter"] },
];

export function findCabin(id: string): Cabin | undefined {
  return CATALOGUE.find((cabin) => cabin.id === id);
}
