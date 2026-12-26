import { useEffect, useMemo, useState } from "react";

interface Volunteer {
  id: string;
  name: string;
  role: "leader" | "medic" | "driver" | "handler";
}

interface Shift {
  id: string;
  title: string;
  startsAt: string;
  endsAt: string;
  base: string;
  volunteers: Volunteer[];
}

type Rota =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "ready"; shifts: Shift[] };

const dayName = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
  timeZone: "Europe/London",
});

const clock = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/London",
});

const roles: Record<Volunteer["role"], string> = {
  leader: "Team leader",
  medic: "Medic",
  driver: "Driver",
  handler: "Dog handler",
};

/** The shift in the address, as in the links of the reminder messages: /?shift=sh-2041 */
function shiftInAddress(): string | null {
  return new URLSearchParams(window.location.search).get("shift");
}

function hours(shift: Shift): string {
  return `${clock.format(new Date(shift.startsAt))} to ${clock.format(new Date(shift.endsAt))}`;
}

function shiftsByDay(shifts: Shift[]): Map<string, Shift[]> {
  const days = new Map<string, Shift[]>();
  for (const shift of shifts) {
    const day = dayName.format(new Date(shift.startsAt));
    if (!days.has(day)) {
      days.set(day, []);
    }
    days.get(day)!.push(shift);
  }
  return days;
}

function useRota(): Rota {
  const [rota, setRota] = useState<Rota>({ state: "loading" });

  useEffect(() => {
    const leaving = new AbortController();

    async function load() {
      try {
        const response = await fetch("/api/rota", { signal: leaving.signal });
        if (!response.ok) {
          throw new Error(`The rota answered with ${response.status}`);
        }
        const { shifts } = (await response.json()) as { shifts: Shift[] };
        setRota({ state: "ready", shifts });
      } catch (error) {
        if (!leaving.signal.aborted) {
          console.error(error);
          setRota({ state: "failed" });
        }
      }
    }

    void load();
    return () => leaving.abort();
  }, []);

  return rota;
}

/** The chosen shift is in the address, so that the back button and a copied link work. */
function useChosenShift() {
  const [chosen, setChosen] = useState(shiftInAddress);

  useEffect(() => {
    const follow = () => setChosen(shiftInAddress());
    window.addEventListener("popstate", follow);
    return () => window.removeEventListener("popstate", follow);
  }, []);

  function choose(id: string | null) {
    window.history.pushState(null, "", id ? `/?shift=${encodeURIComponent(id)}` : "/");
    setChosen(id);
  }

  return { chosen, choose };
}

function ShiftList({ shifts, onChoose }: { shifts: Shift[]; onChoose: (id: string) => void }) {
  const days = useMemo(() => [...shiftsByDay(shifts)], [shifts]);

  if (days.length === 0) {
    return <p>No shifts are planned yet.</p>;
  }
  return days.map(([day, ofDay]) => (
    <section key={day}>
      <h2>{day}</h2>
      <ul>
        {ofDay.map((shift) => (
          <li key={shift.id}>
            <button type="button" onClick={() => onChoose(shift.id)}>
              {shift.title}, {hours(shift)}
            </button>
          </li>
        ))}
      </ul>
    </section>
  ));
}

interface ShiftDetailsProps {
  shifts: Shift[];
  id: string;
  onBack: () => void;
}

function ShiftDetails({ shifts, id, onBack }: ShiftDetailsProps) {
  const shift = shifts.find((candidate) => candidate.id === id);

  if (!shift) {
    return (
      <section>
        <p>This shift is no longer on the rota.</p>
        <button type="button" onClick={onBack}>
          Back to the rota
        </button>
      </section>
    );
  }

  return (
    <section>
      <h2>{shift.title}</h2>
      <p>
        {dayName.format(new Date(shift.startsAt))}, {hours(shift)}, {shift.base}
      </p>
      {shift.volunteers.length === 0 ? (
        <p>Nobody has signed up yet.</p>
      ) : (
        <ul>
          {shift.volunteers.map((volunteer) => (
            <li key={volunteer.id}>
              {volunteer.name}, {roles[volunteer.role]}
            </li>
          ))}
        </ul>
      )}
      <button type="button" onClick={onBack}>
        Back to the rota
      </button>
    </section>
  );
}

export function RotaPage() {
  const rota = useRota();
  const { chosen, choose } = useChosenShift();

  return (
    <main>
      <h1>Cairn Mountain Rescue</h1>
      {rota.state === "loading" && <p>Loading the rota.</p>}
      {rota.state === "failed" && (
        <p role="alert">We can't show the rota right now. Please try again in a few minutes.</p>
      )}
      {rota.state === "ready" &&
        (chosen ? (
          <ShiftDetails shifts={rota.shifts} id={chosen} onBack={() => choose(null)} />
        ) : (
          <ShiftList shifts={rota.shifts} onChoose={choose} />
        ))}
    </main>
  );
}
