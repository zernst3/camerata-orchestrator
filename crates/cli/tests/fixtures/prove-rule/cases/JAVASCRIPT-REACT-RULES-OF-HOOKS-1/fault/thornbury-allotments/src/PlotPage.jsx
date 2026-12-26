import { createContext, use, useEffect, useMemo, useState } from "react";

/** The page of one plot of the allotment society: its beds, the watering plan and the waiting list. */

/** What the member chose in the settings. The app's frame puts the provider around every page. */
export const UnitsContext = createContext("metric");

const SQUARE_FEET = 10.7639;
const LITRES_A_SQUARE_METRE = { seedlings: 4, leaves: 6, roots: 5, fruit: 9 };

async function readJson(address, signal) {
  const answer = await fetch(address, { signal });
  if (!answer.ok) {
    throw new Error(`${address} answered ${answer.status}`);
  }
  return answer.json();
}

/** Reads an address again whenever it changes, and says how far it got. */
function useJson(address) {
  const [result, setResult] = useState({ address: "", data: null, failed: false });

  useEffect(() => {
    const leaving = new AbortController();
    readJson(address, leaving.signal)
      .then((data) => setResult({ address, data, failed: false }))
      .catch((error) => {
        if (!leaving.signal.aborted) {
          console.error(error);
          setResult({ address, data: null, failed: true });
        }
      });
    return () => leaving.abort();
  }, [address]);

  return result.address === address ? result : { address, data: null, failed: false };
}

/** The size of a bed, in the units of the member, once somebody has measured it. */
function BedSize({ squareMetres }) {
  let size = "not measured";
  if (squareMetres) {
    const units = use(UnitsContext);
    size =
      units === "imperial"
        ? `${Math.round(squareMetres * SQUARE_FEET)} sq ft`
        : `${squareMetres.toFixed(1)} m²`;
  }
  return <span>{size}</span>;
}

function BedList({ beds }) {
  if (beds.length === 0) {
    return <p>No beds yet. Mark the first one on the map at the gate.</p>;
  }
  return (
    <ul>
      {beds.map((bed) => (
        <li key={bed.id}>
          {bed.name}, {bed.crop}, <BedSize squareMetres={bed.squareMetres} />
        </li>
      ))}
    </ul>
  );
}

/** Cans of ten litres for each bed that has a size and is not skipped today. */
function cansNeeded(beds, skipped, rain) {
  const fallen = rain?.litresPerSquareMetre ?? 0;
  return beds
    .filter((bed) => bed.squareMetres && !skipped.includes(bed.id))
    .map((bed) => {
      const needed = Math.max(0, LITRES_A_SQUARE_METRE[bed.kind] - fallen) * bed.squareMetres;
      return { id: bed.id, name: bed.name, count: Math.ceil(needed / 10) };
    });
}

function WateringPlan({ plotId, beds }) {
  const { data: rain, failed } = useJson(`/api/plots/${encodeURIComponent(plotId)}/rain`);
  const [skipped, setSkipped] = useState([]);

  if (failed) {
    return <p role="alert">The rain gauge can't be reached. Please look at the soil yourself.</p>;
  }
  if (!rain) {
    return <p role="status">Reading the rain gauge</p>;
  }

  const cans = useMemo(() => cansNeeded(beds, skipped, rain), [beds, skipped, rain]);
  return (
    <section aria-labelledby="watering">
      <h2 id="watering">Watering today</h2>
      <p>{rain.litresPerSquareMetre} litres of rain on each square metre since yesterday.</p>
      <ul>
        {cans.map((bed) => (
          <li key={bed.id}>
            {bed.name}: {bed.count === 0 ? "wet enough" : `${bed.count} cans`}
            <button type="button" onClick={() => setSkipped([...skipped, bed.id])}>
              Not today
            </button>
          </li>
        ))}
      </ul>
      {skipped.length > 0 && (
        <button type="button" onClick={() => setSkipped([])}>
          Show all beds again
        </button>
      )}
    </section>
  );
}

function NeighbourNote({ plotId }) {
  const [text, setText] = useState("");
  const [state, setState] = useState("open");

  async function send(event) {
    event.preventDefault();
    if (state === "sending") {
      return;
    }
    setState("sending");
    try {
      const answer = await fetch(`/api/plots/${encodeURIComponent(plotId)}/notes`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ text }),
      });
      if (!answer.ok) {
        throw new Error(`the note was not sent: ${answer.status}`);
      }
      setText("");
      setState("sent");
    } catch (error) {
      console.error(error);
      setState("failed");
    }
  }

  return (
    <form onSubmit={send}>
      <label>
        A note for the holder of this plot
        <textarea
          value={text}
          maxLength={500}
          disabled={state === "sending"}
          required
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <button type="submit" disabled={state === "sending"}>
        Send
      </button>
      {state === "sent" && <p role="status">Your note is on its way.</p>}
      {state === "failed" && <p role="alert">The note was not sent. Please try again.</p>}
    </form>
  );
}

export function PlotPage({ plotId }) {
  const { data: plot, failed } = useJson(`/api/plots/${encodeURIComponent(plotId)}`);

  if (failed) {
    return <p role="alert">The plot could not be loaded. Please reload the page.</p>;
  }
  if (!plot) {
    return <p role="status">Looking up the plot</p>;
  }
  return (
    <main>
      <h1>Plot {plot.number}</h1>
      <p>Held by {plot.holder}</p>
      <BedList beds={plot.beds} />
      <WateringPlan key={plotId} plotId={plotId} beds={plot.beds} />
      <NeighbourNote plotId={plotId} />
    </main>
  );
}
