import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { z } from "zod";

const memberSchema = z.object({ id: z.string(), name: z.string() });

const plotSchema = z.object({
  id: z.string(),
  number: z.number(),
  squareMetres: z.number(),
  tenant: z.object({ id: z.string(), name: z.string() }).nullable(),
  leaseSince: z.string().nullable(),
  unpaidYears: z.array(z.number()),
  notes: z.array(z.object({ id: z.string(), author: z.string(), text: z.string() })),
  // What the signed-in member may do with this plot. The treasurer marks years as paid, and the chair
  // ends leases.
  can: z.object({ markPaid: z.boolean(), endLease: z.boolean() }),
});

/** An answer of the server other than 2xx, with its short name for the problem. */
class Refused extends Error {
  readonly status: number;
  readonly problem: string;

  constructor(status: number, problem: string) {
    super(`${status} ${problem}`);
    this.status = status;
    this.problem = problem;
  }
}

/** The server knows the signed-in member by the cookie and checks the rights again for every change. */
async function call(address: string, options: { method?: string; body?: unknown; signal?: AbortSignal } = {}) {
  const limit = AbortSignal.timeout(15_000);
  const answer = await fetch(`/api${address}`, {
    method: options.method ?? "GET",
    headers: options.body === undefined ? {} : { "content-type": "application/json" },
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
    signal: options.signal ? AbortSignal.any([options.signal, limit]) : limit,
  });
  const content: unknown = answer.status === 204 ? null : await answer.json().catch(() => null);
  if (!answer.ok) {
    const told = z.object({ problem: z.string() }).safeParse(content);
    throw new Refused(answer.status, told.success ? told.data.problem : "unknown");
  }
  return content;
}

function useMember() {
  return useQuery({
    queryKey: ["member"],
    queryFn: async ({ signal }) => memberSchema.parse(await call("/me", { signal })),
    staleTime: 5 * 60_000,
  });
}

function usePlot(plotId: string) {
  return useQuery({
    queryKey: ["plot", plotId],
    queryFn: async ({ signal }) => plotSchema.parse(await call(`/plots/${plotId}`, { signal })),
  });
}

const longDate = new Intl.DateTimeFormat("en-GB", { dateStyle: "long", timeZone: "Europe/London" });

export function PlotPage({ plotId, onLeft }: { plotId: string; onLeft: () => void }) {
  const queries = useQueryClient();
  const member = useMember();
  const plot = usePlot(plotId);
  const [message, setMessage] = useState("");

  const refresh = () => queries.invalidateQueries({ queryKey: ["plot", plotId] });
  const failed = () => setMessage("Something went wrong. Please try again later.");

  const markPaid = useMutation({
    mutationFn: (year: number) => call(`/plots/${plotId}/payments`, { method: "POST", body: { year } }),
    onMutate: () => setMessage(""),
    onSuccess: refresh,
    onError: (error) => {
      if (error instanceof Refused && error.status === 403) {
        setMessage("Only the treasurer can mark a year as paid.");
      } else {
        failed();
      }
    },
  });

  // Only the server knows who has the key to the shed this season.
  const bookShed = useMutation({
    mutationFn: () => call("/shed/bookings", { method: "POST", body: { plotId } }),
    onMutate: () => setMessage(""),
    onSuccess: () => setMessage("The shed is yours on Saturday from 9 to 12."),
    onError: (error) => {
      if (error instanceof Refused && error.problem === "no-shed-key") {
        setMessage("Only members with a key can book the shed. Ask Marjorie on plot 4 for one.");
      } else {
        failed();
      }
    },
  });

  if (member.isPending || plot.isPending) {
    return <p role="status">Loading the plot…</p>;
  }
  if (member.isError || plot.isError) {
    return (
      <p role="alert">
        We couldn't load this plot.{" "}
        <button type="button" onClick={() => Promise.all([member.refetch(), plot.refetch()])}>
          Try again
        </button>
      </p>
    );
  }

  const { number, squareMetres, tenant, leaseSince, unpaidYears, notes, can } = plot.data;

  return (
    <main>
      <h1>Plot {number}</h1>
      <p>
        {squareMetres} m²,{" "}
        {tenant && leaseSince
          ? `let to ${tenant.name} since ${longDate.format(new Date(leaseSince))}`
          : "free at the moment"}
      </p>
      <p role="status">{message}</p>

      <section aria-labelledby="rent">
        <h2 id="rent">Rent</h2>
        {unpaidYears.length === 0 && <p>Everything is paid.</p>}
        <ul>
          {unpaidYears.map((year) => (
            <li key={year}>
              {year} is open.{" "}
              <button
                type="button"
                disabled={!can.markPaid || markPaid.isPending}
                onClick={() => markPaid.mutate(year)}
              >
                Mark as paid
              </button>
            </li>
          ))}
        </ul>
        {unpaidYears.length > 0 && !can.markPaid && <p>Only the treasurer can mark a year as paid.</p>}
      </section>

      {tenant && (
        <section aria-labelledby="lease">
          <h2 id="lease">Lease</h2>
          <p>A lease runs from March to March, with notice by the end of November.</p>
          {can.endLease && <EndLease plotId={plotId} tenant={tenant.name} onEnded={onLeft} />}
        </section>
      )}

      <Notes plotId={plotId} notes={notes} onAdded={refresh} />

      {tenant?.id === member.data.id && (
        <section aria-labelledby="shed">
          <h2 id="shed">Tool shed</h2>
          <button type="button" disabled={bookShed.isPending} onClick={() => bookShed.mutate()}>
            Book the shed for Saturday
          </button>
        </section>
      )}
    </main>
  );
}

function EndLease({ plotId, tenant, onEnded }: { plotId: string; tenant: string; onEnded: () => void }) {
  const queries = useQueryClient();
  const end = useMutation({
    mutationFn: () => call(`/plots/${plotId}/lease`, { method: "DELETE" }),
    onSuccess: async () => {
      await queries.invalidateQueries({ queryKey: ["plot", plotId] });
      onEnded();
    },
  });

  const ask = () => {
    if (window.confirm(`End the lease of ${tenant}?`)) {
      end.mutate();
    }
  };

  return (
    <>
      <button type="button" disabled={end.isPending} onClick={ask}>
        End the lease
      </button>
      {end.isError && (
        <p role="alert">
          {end.error instanceof Refused && end.error.status === 403
            ? "Only the chair can end a lease."
            : "Something went wrong. Please try again later."}
        </p>
      )}
    </>
  );
}

type NotesProps = {
  plotId: string;
  notes: z.infer<typeof plotSchema>["notes"];
  onAdded: () => Promise<void>;
};

/** What the neighbours should know about a plot. Every member can write here. */
function Notes({ plotId, notes, onAdded }: NotesProps) {
  const [text, setText] = useState("");
  const add = useMutation({
    mutationFn: () => call(`/plots/${plotId}/notes`, { method: "POST", body: { text: text.trim() } }),
    onSuccess: async () => {
      setText("");
      await onAdded();
    },
  });

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim() && !add.isPending) {
      add.mutate();
    }
  };

  return (
    <section aria-labelledby="notes">
      <h2 id="notes">Notes</h2>
      <ul>
        {notes.map((note) => (
          <li key={note.id}>
            <strong>{note.author}</strong> {note.text}
          </li>
        ))}
      </ul>
      <form onSubmit={submit}>
        <label htmlFor="note">New note</label>
        <textarea id="note" maxLength={500} value={text} onChange={(e) => setText(e.target.value)} />
        <button type="submit" disabled={add.isPending}>
          Add note
        </button>
        {add.isError && <p role="alert">The note wasn't saved. Please try again.</p>}
      </form>
    </section>
  );
}
