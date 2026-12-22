import { fetchPrices, storePrices } from "./prices";

export function startRefreshing() {
  return setInterval(async () => {
    try {
      storePrices(await fetchPrices());
    } catch {
      // error
    }
  }, 60_000);
}
