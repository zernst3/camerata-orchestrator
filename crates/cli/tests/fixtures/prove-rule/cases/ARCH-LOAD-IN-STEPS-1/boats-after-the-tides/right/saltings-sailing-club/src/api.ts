import { queryOptions } from "@tanstack/react-query";

export type Tide = { at: string; kind: "high" | "low"; metres: number };
export type BoatOut = {
  id: string;
  name: string;
  berth: string;
  leaves: string;
  seatsLeft: number;
};
export type Duty = { id: string; task: string; from: string; until: string; helper: string | null };
export type Boat = {
  id: string;
  name: string;
  built: number;
  draughtCm: number;
  skipperId: string;
};
export type Skipper = { id: string; name: string; certificate: string; radioCall: string };

export class ApiError extends Error {
  constructor(readonly status: number) {
    super(`The server answered ${status}`);
  }
}

/** Reads one address of the club's API. The session is a cookie of the same site. */
async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const answer = await fetch(`/api${path}`, {
    headers: { accept: "application/json" },
    signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
  });
  if (!answer.ok) {
    throw new ApiError(answer.status);
  }
  return (await answer.json()) as T;
}

export async function joinBoat(day: string, boatId: string): Promise<void> {
  const answer = await fetch(`/api/days/${day}/boats/${encodeURIComponent(boatId)}/crew`, {
    method: "POST",
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) {
    throw new ApiError(answer.status);
  }
}

export const tidesOn = (day: string) =>
  queryOptions({
    queryKey: ["tides", day],
    queryFn: ({ signal }) => read<Tide[]>(`/days/${day}/tides`, signal),
  });

export const boatsOn = (day: string) =>
  queryOptions({
    queryKey: ["boats", day],
    queryFn: ({ signal }) => read<BoatOut[]>(`/days/${day}/boats`, signal),
  });

export const dutiesOn = (day: string) =>
  queryOptions({
    queryKey: ["duties", day],
    queryFn: ({ signal }) => read<Duty[]>(`/days/${day}/duties`, signal),
  });

export const boatById = (boatId: string) =>
  queryOptions({
    queryKey: ["boat", boatId],
    queryFn: ({ signal }) => read<Boat>(`/boats/${encodeURIComponent(boatId)}`, signal),
  });

export const skipperById = (skipperId: string) =>
  queryOptions({
    queryKey: ["skipper", skipperId],
    queryFn: ({ signal }) => read<Skipper>(`/skippers/${encodeURIComponent(skipperId)}`, signal),
  });

/** The day in the club's own time zone, as the API writes it: 2026-07-04. */
export function today(): string {
  return new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/London" }).format(new Date());
}

export function dayAfter(day: string, days: number): string {
  const date = new Date(`${day}T12:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}

export function isDay(text: string | undefined): text is string {
  return !!text && /^\d{4}-\d{2}-\d{2}$/.test(text) && !Number.isNaN(Date.parse(text));
}
