"use client";

import { useEffect, useState, type ReactNode } from "react";

const TEXT_SIZES = ["normal", "large", "largest"] as const;
type Size = (typeof TEXT_SIZES)[number];

const CURRENCIES = ["GBP", "EUR"] as const;
type Currency = (typeof CURRENCIES)[number];

type Price = {
  name: string;
  includes: string;
  adult: Record<Currency, number>;
  child: Record<Currency, number>;
};

/** What the visitor chose on an earlier visit. A browser can refuse the storage altogether. */
function remembered<T extends string>(name: string, choices: readonly T[]): T {
  try {
    const stored = window.localStorage.getItem(name);
    return choices.find((choice) => choice === stored) ?? choices[0];
  } catch {
    return choices[0];
  }
}

function remember(name: string, choice: string) {
  try {
    window.localStorage.setItem(name, choice);
  } catch {
    // The choice then holds for this visit only.
  }
}

/** Lets a visitor read every page in larger letters. */
export function TextSize({ children }: { children: ReactNode }) {
  const [size, setSize] = useState<Size>("normal");

  useEffect(() => {
    setSize(remembered("text-size", TEXT_SIZES));
  }, []);

  function choose(next: Size) {
    setSize(next);
    remember("text-size", next);
  }

  return (
    <div className={`text-${size}`}>
      <fieldset>
        <legend>Size of the letters</legend>
        {TEXT_SIZES.map((choice) => (
          <button key={choice} type="button" aria-pressed={choice === size} onClick={() => choose(choice)}>
            {choice}
          </button>
        ))}
      </fieldset>
      {children}
    </div>
  );
}

/** How many places are free on the next three days of a walk. The booking office counts them. */
export function PlacesLeft({ walk }: { walk: string }) {
  const [days, setDays] = useState<{ day: string; free: number }[]>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const left = new AbortController();
    fetch(`${process.env.NEXT_PUBLIC_BOOKING_URL}/walks/${walk}/places?days=3`, {
      signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]),
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the places answered ${response.status}`);
        setDays((await response.json()) as { day: string; free: number }[]);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, [walk]);

  if (failed) return <p>Please call the hut to ask for free places.</p>;
  if (!days) return <p>Looking for free places…</p>;
  return (
    <ul aria-label="Free places">
      {days.map(({ day, free }) => (
        <li key={day}>
          {day}: {free === 0 ? "full" : `${free} places left`}
        </li>
      ))}
    </ul>
  );
}

export function PriceList({ prices }: { prices: Price[] }) {
  const [currency, setCurrency] = useState<Currency>();

  useEffect(() => {
    setCurrency(remembered("currency", CURRENCIES));
  }, []);

  if (!currency) return null;

  const money = new Intl.NumberFormat("en-GB", { style: "currency", currency, maximumFractionDigits: 0 });
  return (
    <section aria-label="Price list">
      <label>
        Show prices in
        <select
          value={currency}
          onChange={(event) => {
            const next = event.target.value as Currency;
            setCurrency(next);
            remember("currency", next);
          }}
        >
          <option value="GBP">pounds</option>
          <option value="EUR">euros</option>
        </select>
      </label>
      <table>
        <thead>
          <tr>
            <th scope="col">Walk</th>
            <th scope="col">Grown-ups</th>
            <th scope="col">Children from 6 to 15</th>
            <th scope="col">Included</th>
          </tr>
        </thead>
        <tbody>
          {prices.map((price) => (
            <tr key={price.name}>
              <th scope="row">{price.name}</th>
              <td>{money.format(price.adult[currency])}</td>
              <td>{money.format(price.child[currency])}</td>
              <td>{price.includes}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
