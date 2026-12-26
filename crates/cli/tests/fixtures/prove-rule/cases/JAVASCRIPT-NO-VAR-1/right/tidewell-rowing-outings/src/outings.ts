import { z } from "zod";

declare global {
  /** The visit counter, which the club's web server puts into every page unless it is blocked. */
  var plausible: ((event: string, options?: { props: Record<string, string> }) => void) | undefined;
}

const outingSchema = z.object({
  id: z.uuid(),
  boat: z.enum(["single", "double", "quad", "eight"]),
  cox: z.string().nullable(),
  startsAt: z.iso.datetime(),
  seats: z.number().int().positive(),
  taken: z.number().int().nonnegative(),
  joined: z.boolean(),
});

const outingList = z.object({ outings: z.array(outingSchema).max(200) });

type Outing = z.infer<typeof outingSchema>;
type Boat = Outing["boat"];

const boatNames: Record<Boat, string> = {
  single: "Single",
  double: "Double",
  quad: "Quad",
  eight: "Eight",
};

const dayFormat = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
  timeZone: "Europe/London",
});

const timeFormat = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/London",
});

function element<T extends HTMLElement>(id: string, kind: new () => T): T {
  const found = document.getElementById(id);
  if (!(found instanceof kind)) {
    throw new Error(`The page has no ${kind.name} with the id ${id}.`);
  }
  return found;
}

const boatFilter = element("boat", HTMLSelectElement);
const message = element("message", HTMLParagraphElement);
const dayList = element("days", HTMLUListElement);
const outingItems = element("outings", HTMLUListElement);

let outings: Outing[] = [];

async function loadOutings(): Promise<Outing[]> {
  const response = await fetch("/api/outings?days=14", {
    headers: { accept: "application/json" },
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) {
    throw new Error(`The outings answered with ${response.status}.`);
  }
  return outingList.parse(await response.json()).outings;
}

function dayOf(outing: Outing): string {
  return dayFormat.format(new Date(outing.startsAt));
}

function freeSeats(outing: Outing): number {
  return Math.max(0, outing.seats - outing.taken);
}

/** The outings of the chosen kind of boat, the earliest first. */
function chosenOutings(): Outing[] {
  const boat = boatFilter.value;
  return outings
    .filter((outing) => boat === "all" || outing.boat === boat)
    .toSorted((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt));
}

/** How many seats are still free on each day, in the order of the list. */
function freeSeatsByDay(list: Outing[]): Map<string, number> {
  const seats = new Map<string, number>();
  for (const outing of list) {
    const day = dayOf(outing);
    seats.set(day, (seats.get(day) ?? 0) + freeSeats(outing));
  }
  return seats;
}

function dayItem(day: string, seats: number): HTMLLIElement {
  const item = document.createElement("li");
  item.textContent = seats === 1 ? `${day}: 1 free seat` : `${day}: ${seats} free seats`;
  return item;
}

function joinButton(outing: Outing): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  if (outing.joined) {
    button.textContent = "You are in this boat";
    button.disabled = true;
  } else if (freeSeats(outing) === 0) {
    button.textContent = "Full";
    button.disabled = true;
  } else {
    button.textContent = "Take a seat";
    button.addEventListener("click", () => void join(outing, button));
  }
  return button;
}

function outingItem(outing: Outing): HTMLLIElement {
  const item = document.createElement("li");
  const text = document.createElement("span");
  const time = timeFormat.format(new Date(outing.startsAt));
  const cox = outing.cox ? `, cox ${outing.cox}` : "";
  text.textContent = `${dayOf(outing)}, ${time}: ${boatNames[outing.boat]}${cox} `;
  item.append(text, joinButton(outing));
  return item;
}

function show(): void {
  const list = chosenOutings();
  const days = [...freeSeatsByDay(list)].map(([day, seats]) => dayItem(day, seats));
  dayList.replaceChildren(...days);
  outingItems.replaceChildren(...list.map(outingItem));
  message.textContent = list.length === 0 ? "No outings for this boat in the next two weeks." : "";
}

async function join(outing: Outing, button: HTMLButtonElement): Promise<void> {
  button.disabled = true;
  try {
    const response = await fetch(`/api/outings/${outing.id}/seat`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: "{}",
      signal: AbortSignal.timeout(10_000),
    });
    if (response.status === 409) {
      outings = await loadOutings();
      show();
      message.textContent = "Somebody else took the last seat of this boat.";
      return;
    }
    if (!response.ok) {
      throw new Error(`The seat answered with ${response.status}.`);
    }
    outings = outings.map((other) =>
      other.id === outing.id && !other.joined
        ? { ...other, taken: other.taken + 1, joined: true }
        : other,
    );
    show();
    globalThis.plausible?.("Seat taken", { props: { boat: outing.boat } });
  } catch (error) {
    console.error(error);
    button.disabled = false;
    message.textContent = "The seat could not be taken. Please try again.";
  }
}

async function start(): Promise<void> {
  message.textContent = "Loading the outings.";
  try {
    outings = await loadOutings();
    show();
    boatFilter.addEventListener("change", show);
  } catch (error) {
    console.error(error);
    message.textContent = "The outings could not be loaded. Please reload the page.";
  }
}

void start();
