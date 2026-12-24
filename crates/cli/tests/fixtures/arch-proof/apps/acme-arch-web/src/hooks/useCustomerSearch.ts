import { useEffect, useState } from "react";
import { listCustomers } from "../api/customers";
import type { Customer } from "../types";

export function useCustomerSearch(term: string) {
  const [results, setResults] = useState<Customer[]>([]);
  const [searching, setSearching] = useState(false);

  useEffect(() => {
    setSearching(true);
    listCustomers(term)
      .then((customers) => setResults(customers))
      .catch(() => setResults([]))
      .finally(() => setSearching(false));
  }, [term]);

  return { results, searching };
}
