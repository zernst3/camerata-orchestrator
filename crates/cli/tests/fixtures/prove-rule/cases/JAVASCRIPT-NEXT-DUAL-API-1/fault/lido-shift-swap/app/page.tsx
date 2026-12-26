"use client";

import { useEffect, useState } from "react";

import { idToken, signInAgain } from "@/lib/session";

interface Shift {
  id: string;
  day: string;
  hours: string;
  pool: string;
  lifeguard: string;
  mine: boolean;
  offered: boolean;
}

interface Week {
  label: string;
  shifts: Shift[];
}

/** The air at the outdoor pool, from the open weather service. */
async function airTemperature(signal: AbortSignal): Promise<number> {
  const place = "latitude=54.32&longitude=10.14";
  const answer = await fetch(
    `https://api.open-meteo.com/v1/forecast?${place}&current=temperature_2m`,
    { signal },
  );
  if (!answer.ok) {
    throw new Error(`weather: ${answer.status}`);
  }
  const forecast: { current: { temperature_2m: number } } = await answer.json();
  return forecast.current.temperature_2m;
}

async function loadWeek(weeksAhead: number, signal: AbortSignal): Promise<Week> {
  const answer = await fetch(`${process.env.NEXT_PUBLIC_API_URL}/shifts?ahead=${weeksAhead}`, {
    headers: { Authorization: `Bearer ${await idToken()}` },
    signal,
  });
  if (answer.status === 401) return signInAgain();
  if (!answer.ok) {
    throw new Error(`shifts: ${answer.status}`);
  }
  return answer.json();
}

async function offerShift(id: string): Promise<void> {
  const answer = await fetch(`${process.env.NEXT_PUBLIC_API_URL}/shifts/${id}/offer`, {
    headers: { Authorization: `Bearer ${await idToken()}` },
    method: "POST",
  });
  if (answer.status === 401) return signInAgain();
  // 409: a colleague or a second window was faster. The list shows it after loading again.
  if (!answer.ok && answer.status !== 409) {
    throw new Error(`offer: ${answer.status}`);
  }
}

export default function ShiftsPage() {
  const [weeksAhead, setWeeksAhead] = useState(0);
  const [loads, setLoads] = useState(0);
  const [week, setWeek] = useState<Week>();
  const [problem, setProblem] = useState("");
  const [offering, setOffering] = useState("");
  const [air, setAir] = useState<number>();

  useEffect(() => {
    const stop = new AbortController();
    loadWeek(weeksAhead, stop.signal).then(
      (loaded) => {
        setWeek(loaded);
        setProblem("");
      },
      () => {
        if (!stop.signal.aborted) setProblem("The shifts could not be loaded.");
      },
    );
    return () => stop.abort();
  }, [weeksAhead, loads]);

  useEffect(() => {
    const stop = new AbortController();
    // The page is complete without the weather, so a failure only leaves the line out.
    airTemperature(stop.signal).then(setAir, () => setAir(undefined));
    return () => stop.abort();
  }, []);

  async function offer(shift: Shift) {
    setOffering(shift.id);
    try {
      await offerShift(shift.id);
      setLoads((n) => n + 1);
    } catch {
      setProblem("The shift was not offered. Please try again.");
    } finally {
      setOffering("");
    }
  }

  return (
    <>
      <h1>{week ? week.label : "Shifts"}</h1>
      {air !== undefined && <p>{Math.round(air)} °C at the outdoor pool</p>}
      {problem && <p role="alert">{problem}</p>}
      <button disabled={weeksAhead === 0} onClick={() => setWeeksAhead((n) => n - 1)}>
        Week before
      </button>
      <button disabled={weeksAhead === 8} onClick={() => setWeeksAhead((n) => n + 1)}>
        Week after
      </button>
      <ul>
        {week?.shifts.map((shift) => (
          <li key={shift.id}>
            {shift.day}, {shift.hours}, {shift.pool}: {shift.lifeguard}
            {shift.offered && " (looking for a swap)"}
            {shift.mine && !shift.offered && (
              <button disabled={offering !== ""} onClick={() => offer(shift)}>
                Offer for a swap
              </button>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}
