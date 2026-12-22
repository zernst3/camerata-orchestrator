"use client";

import Link from "next/link";
import { useEffect, useState } from "react";

type SearchResult = { id: string; name: string; price_cents: number };

export function ProductSearch() {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchResult[]>([]);

  useEffect(() => {
    if (query.trim().length < 2) {
      setResults([]);
      return;
    }
    const controller = new AbortController();
    fetch(`/api/search?q=${encodeURIComponent(query)}`, { signal: controller.signal })
      .then((res) => res.json())
      .then((data) => setResults(data.results ?? []))
      .catch((err) => {
        if (err.name !== "AbortError") console.error(err);
      });
    return () => controller.abort();
  }, [query]);

  return (
    <div>
      <input
        type="search"
        placeholder="Search products"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
      />
      <ul>
        {results.map((result) => (
          <li key={result.id}>
            <Link href={`/products/${result.id}`}>{result.name}</Link>
          </li>
        ))}
      </ul>
    </div>
  );
}
