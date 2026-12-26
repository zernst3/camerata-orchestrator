import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

type Tide = { at: string; kind: "high" | "low"; heightM: number };

const TIDES = "https://quillback-marina.example/api/public/tides/today";

function TideTimes() {
  const [tides, setTides] = useState<Tide[]>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const left = new AbortController();
    fetch(TIDES, { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the tides answered ${response.status}`);
        setTides((await response.json()) as Tide[]);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, []);

  if (failed) return <p>No tide times at the moment.</p>;
  if (!tides) return <p>Loading the tide times…</p>;
  return (
    <table>
      <caption>Tides at Quillback today</caption>
      <tbody>
        {tides.map((tide) => (
          <tr key={tide.at}>
            <th scope="row">{tide.kind === "high" ? "High water" : "Low water"}</th>
            <td>{tide.at}</td>
            <td>{tide.heightM.toFixed(1)} m</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Fills the corner that a partner's page keeps free for the tide times. */
const corner = document.querySelector("[data-quillback-tides]");
if (corner) createRoot(corner).render(<TideTimes />);
