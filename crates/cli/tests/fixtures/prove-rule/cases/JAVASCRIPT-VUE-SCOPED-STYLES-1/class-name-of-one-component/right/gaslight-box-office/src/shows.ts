import DOMPurify from "dompurify";

export interface Performance {
  id: string;
  startsAt: string;
  seatsLeft: number;
}

export interface Show {
  id: string;
  name: string;
  /** The dramaturg's introduction, as HTML from the theatre's own editor. */
  introduction: string;
  priceCents: number;
  performances: Performance[];
}

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

const curtain = new Intl.DateTimeFormat("en-IE", {
  weekday: "short",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/Dublin",
});

export function price(cents: number): string {
  return euros.format(cents / 100);
}

export function curtainTime(startsAt: string): string {
  return curtain.format(new Date(startsAt));
}

export async function loadShows(signal: AbortSignal): Promise<Show[]> {
  const response = await fetch("/api/shows", { signal });
  if (!response.ok) {
    throw new Error(`The programme answered with ${response.status}`);
  }
  const shows = (await response.json()) as Show[];
  return shows.map((show) => ({
    ...show,
    introduction: DOMPurify.sanitize(show.introduction),
  }));
}
