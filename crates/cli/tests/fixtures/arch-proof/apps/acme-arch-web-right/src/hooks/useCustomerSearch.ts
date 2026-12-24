import { useEffect, useState } from "react";
import { listCustomers } from "../api/customers";
import type { Customer } from "../types";

export function useCustomerSearch(term: string) {
  const [results, setResults] = useState<Customer[]>([]);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setSearching(true);
    setError(null);
    listCustomers(term, controller.signal)
      .then((customers) => setResults(customers))
      .catch((e: Error) => {
        if (e.name === "AbortError") return;
        setResults([]);
        setError(e.message);
      })
      .finally(() => {
        if (!controller.signal.aborted) setSearching(false);
      });
    return () => controller.abort();
  }, [term]);

  return { results, searching, error };
}
