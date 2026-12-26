import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

import { AskTheGardener, Basket, PlantList, PlantPage, type BasketLine, type Plant } from "./shop";

function Shop() {
  const [plants, setPlants] = useState<Plant[]>();
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState<Plant>();
  const [lines, setLines] = useState<BasketLine[]>([]);

  useEffect(() => {
    const left = new AbortController();
    fetch("/api/plants?limit=200", { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the plants answered ${response.status}`);
        setPlants((await response.json()) as Plant[]);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, []);

  function add(plant: Plant, pots: number) {
    setLines((now) => {
      const before = now.find((line) => line.plant.id === plant.id)?.pots ?? 0;
      return [...now.filter((line) => line.plant.id !== plant.id), { plant, pots: before + pots }];
    });
  }

  if (failed) return <p role="alert">The shop could not be loaded. Please try again later.</p>;
  if (!plants) return <p>Loading the plants…</p>;
  const similar = plants.filter((p) => p.id !== open?.id && p.light === open?.light).slice(0, 4);
  return (
    <main>
      {open ? (
        <>
          <button type="button" onClick={() => setOpen(undefined)}>
            All plants
          </button>
          <PlantPage key={open.id} plant={open} similar={similar} onAdd={add} />
        </>
      ) : (
        <PlantList plants={plants} onOpen={setOpen} />
      )}
      <Basket
        lines={lines}
        onRemove={(plantId) => setLines((now) => now.filter((line) => line.plant.id !== plantId))}
        onOrder={() => {
          const chosen = lines.map((line) => `${line.plant.id}:${line.pots}`).join(",");
          window.location.assign(`/delivery?plants=${encodeURIComponent(chosen)}`);
        }}
      />
      <AskTheGardener />
    </main>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <Shop />
    </ErrorBoundary>
  </StrictMode>,
);
