import { CATALOGUE, type Cabin } from "./catalogue.js";
import { lowestNightCents } from "./pricing.js";

export type CabinCard = {
  id: string;
  title: string;
  facts: string[];
  fromCents: number;
};

function cabinCard(cabin: Cabin): CabinCard {
  const facts = [`Sleeps ${cabin.sleeps}`, cabin.dogs ? "Dogs welcome" : "No dogs"];
  if (cabin.closedIn.includes("winter")) {
    facts.push("Closed from November to February");
  }
  return {
    id: cabin.id,
    title: cabin.name,
    facts,
    fromCents: lowestNightCents(cabin),
  };
}

export function cabinCards(): CabinCard[] {
  return CATALOGUE.map(cabinCard);
}

export function findCabin(id: string): Cabin | undefined {
  return CATALOGUE.find((cabin) => cabin.id === id);
}
