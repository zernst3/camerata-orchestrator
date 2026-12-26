import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { routePath } from "hono/route";
import { z } from "zod";

const settings = z
  .object({
    DISPATCH_URL: z.url(),
    DISPATCH_TOKEN: z.string().min(20),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const reference = z.string().regex(/^PF-\d{8}$/);
const postcode = z
  .string()
  .transform((text) => text.replace(/\s/g, "").toUpperCase())
  .pipe(z.string().regex(/^[A-Z0-9]{5,8}$/));

const Stop = z.object({
  at: z.iso.datetime(),
  place: z.string(),
  event: z.enum(["collected", "at-depot", "on-the-bike", "handed-over", "nobody-home"]),
});

const ParcelAnswer = z.object({
  reference: z.string(),
  postcode: z.string(),
  promisedBy: z.iso.datetime(),
  stops: z.array(Stop),
});

const RoundAnswer = z.object({ parcels: z.array(ParcelAnswer) });

const DepotAnswer = z.object({
  depots: z.array(
    z.object({
      name: z.string(),
      street: z.string(),
      opens: z.string(),
      closes: z.string(),
    }),
  ),
});

interface TrackingStep {
  at: string;
  text: string;
}

interface Tracking {
  reference: string;
  promisedBy: string;
  delivered: boolean;
  steps: TrackingStep[];
}

const wording: Record<z.infer<typeof Stop>["event"], string> = {
  collected: "Collected from the sender",
  "at-depot": "Sorted at our depot",
  "on-the-bike": "On the bike",
  "handed-over": "Handed over",
  "nobody-home": "Nobody was home",
};

class DispatchProblem extends Error {
  constructor(readonly status: number) {
    super(`Dispatch answered with ${status}`);
  }
}

async function askDispatch(path: string): Promise<Response> {
  const response = await fetch(new URL(path, settings.DISPATCH_URL), {
    headers: { authorization: `Bearer ${settings.DISPATCH_TOKEN}` },
    signal: AbortSignal.timeout(5_000),
  });
  if (!response.ok) {
    throw new DispatchProblem(response.status);
  }
  return response;
}

function toStep(stop: z.infer<typeof Stop>): TrackingStep {
  return { at: stop.at, text: `${wording[stop.event]}, ${stop.place}` };
}

/** One parcel, or undefined when the reference and the postcode don't belong together. */
async function findParcel(ref: string, code: string): Promise<Tracking | undefined> {
  const response = await askDispatch(`/v2/parcels/${encodeURIComponent(ref)}`);
  const parcel: any = ParcelAnswer.parse(await response.json());
  if (parcel.postcode !== code) {
    return undefined;
  }
  return {
    reference: parcel.reference,
    promisedBy: parcel.promisedBy,
    delivered: parcel.stops.at(-1)?.event === "handed-over",
    steps: parcel.stops.map(toStep),
  };
}

/** How many parcels are on the bikes now, for the counter on the front page. */
async function countOnTheBikes(): Promise<number> {
  const response = await askDispatch("/v2/rounds/today");
  const { parcels } = RoundAnswer.parse(await response.json());
  return parcels.filter((parcel) => parcel.stops.at(-1)?.event === "on-the-bike").length;
}

async function listDepots() {
  const response = await askDispatch("/v2/depots");
  return DepotAnswer.parse(await response.json()).depots;
}

/** Writes down how long a piece of work took, whether it went well or not. */
// `any[]`, because `unknown[]` would refuse every function that has typed parameters.
function timed<Work extends (...args: any[]) => Promise<unknown>>(name: string, work: Work) {
  return async (...args: Parameters<Work>): Promise<Awaited<ReturnType<Work>>> => {
    const start = performance.now();
    try {
      return (await work(...args)) as Awaited<ReturnType<Work>>;
    } finally {
      console.info("timed", { name, ms: Math.round(performance.now() - start) });
    }
  };
}

/** Keeps an answer for a while. A failed load is not kept, so the next visitor asks again. */
function remember<Answer>(load: () => Promise<Answer>, ms: number): () => Promise<Answer> {
  let kept: { until: number; answer: Promise<Answer> } | undefined;
  return () => {
    if (!kept || kept.until < Date.now()) {
      const answer = load();
      kept = { until: Date.now() + ms, answer };
      answer.catch(() => {
        kept = undefined;
      });
    }
    return kept.answer;
  };
}

const trackParcel = timed("parcel", findParcel);
const depotsOfToday = remember(timed("depots", listDepots), 60 * 60 * 1000);
const bikesNow = remember(timed("rounds", countOnTheBikes), 60 * 1000);

const app = new Hono();

app.get("/health", (c) => c.json({ status: "ok" }));

app.get("/parcels/:reference", async (c) => {
  const ref = reference.safeParse(c.req.param("reference"));
  const code = postcode.safeParse(c.req.query("postcode"));
  if (!ref.success || !code.success) {
    return c.json({ problem: "reference-or-postcode" }, 400);
  }
  const parcel = await trackParcel(ref.data, code.data);
  if (!parcel) {
    return c.json({ problem: "no-such-parcel" }, 404);
  }
  c.header("Cache-Control", "no-store");
  return c.json(parcel);
});

app.get("/depots", async (c) => {
  c.header("Cache-Control", "public, max-age=600");
  return c.json({ depots: await depotsOfToday() });
});

app.get("/on-the-bikes", async (c) => {
  c.header("Cache-Control", "public, max-age=60");
  return c.json({ parcels: await bikesNow() });
});

app.notFound((c) => c.json({ problem: "no-such-page" }, 404));

app.onError((error, c) => {
  if (error instanceof DispatchProblem && error.status === 404) {
    return c.json({ problem: "no-such-parcel" }, 404);
  }
  console.error("tracking request failed", { route: routePath(c), error });
  return c.json({ problem: "try-again-later" }, 502);
});

serve({ fetch: app.fetch, port: settings.PORT }, ({ port }) => {
  console.info(`Tracking listens on port ${port}`);
});
