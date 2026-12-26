import { useEffect, useRef, useState } from "react";

import { Button } from "./ui";

export type Departure = {
  id: string;
  route: string;
  leavesAt: string;
  vehicleMetresLeft: number;
  state: "on time" | "late" | "cancelled";
};

const ROUTES = ["All routes", "Skerrow to Linn", "Linn to Skerrow", "Skerrow to Outer Holm"];

const time = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", timeZone: "Europe/London" });

function RouteFilter({ route, onRoute }: { route: string; onRoute: (route: string) => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => !box.current?.contains(event.target as Node) && setOpen(false);
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  return (
    <div className="popover" ref={box} onKeyDown={(event) => event.key === "Escape" && setOpen(false)}>
      <button type="button" className="button quiet" aria-expanded={open} onClick={() => setOpen(!open)}>
        {route}
      </button>
      {open && (
        <fieldset>
          <legend>Route</legend>
          {ROUTES.map((name) => (
            <label key={name}>
              <input type="radio" name="route" checked={name === route} onChange={() => onRoute(name)} />
              {name}
            </label>
          ))}
        </fieldset>
      )}
    </div>
  );
}

/** The minutes until the next departure, counted down on the big screen above the desk. */
function NextDeparture({ departures }: { departures: Departure[] }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 15_000);
    return () => clearInterval(timer);
  }, []);

  const departure = departures.find((d) => d.state !== "cancelled" && Date.parse(d.leavesAt) > now);
  if (!departure) return <p>No more departures today.</p>;
  const minutes = Math.ceil((Date.parse(departure.leavesAt) - now) / 60_000);
  return (
    <p>
      Next: {departure.route} in {minutes} {minutes === 1 ? "minute" : "minutes"}
    </p>
  );
}

function StateBadge({ state }: { state: Departure["state"] }) {
  return <span className={`badge ${state.replace(" ", "-")}`}>{state}</span>;
}

type Props = { departures: Departure[]; onSell: (departure: Departure) => void };

export function Departures({ departures, onSell }: Props) {
  const [route, setRoute] = useState(ROUTES[0]!);
  const shown = departures.filter((d) => route === ROUTES[0] || d.route === route);
  return (
    <section aria-label="Departures">
      <NextDeparture departures={departures} />
      <RouteFilter route={route} onRoute={setRoute} />
      <table>
        <tbody>
          {shown.map((departure) => (
            <tr key={departure.id}>
              <th scope="row">{time.format(new Date(departure.leavesAt))}</th>
              <td>{departure.route}</td>
              <td>
                <StateBadge state={departure.state} />
              </td>
              <td>{departure.vehicleMetresLeft} m for vehicles</td>
              <td>
                {departure.state !== "cancelled" && <Button onClick={() => onSell(departure)}>Sell tickets</Button>}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
