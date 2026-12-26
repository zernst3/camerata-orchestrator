import {
  QueryClient,
  QueryClientProvider,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { type FormEvent, useState } from "react";

interface Walk {
  id: string;
  title: string;
  startsAt: string;
  meetingPoint: string;
  guide: string;
  placesLeft: number;
  /** Whether the signed-in guest has a place on this walk. */
  booked: boolean;
}

interface Guest {
  name: string;
  reminder: "none" | "evening-before" | "two-hours";
}

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 5 * 60_000, refetchOnWindowFocus: false, retry: 1 } },
});

async function api<T>(method: string, path: string, body?: unknown): Promise<T> {
  const answer = await fetch(`/api${path}`, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(15_000),
  });
  if (!answer.ok) {
    throw new Error(`The server answered ${answer.status}`);
  }
  return answer.status === 204 ? (undefined as T) : ((await answer.json()) as T);
}

const startOf = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/London",
});

const months = ["Oct", "Nov", "Dec", "Jan", "Feb", "Mar"] as const;
type Month = (typeof months)[number];

/** The page opens with the current month, and in summer with the first month of the season. */
function firstMonth(): Month {
  const now = new Date().toLocaleString("en-GB", { month: "short", timeZone: "Europe/London" });
  return months.find((month) => month === now) ?? "Oct";
}

function MonthTabs({ month, onChange }: { month: Month; onChange: (month: Month) => void }) {
  return (
    <nav aria-label="Month">
      {months.map((m) => (
        <button key={m} type="button" aria-pressed={m === month} onClick={() => onChange(m)}>
          {m}
        </button>
      ))}
    </nav>
  );
}

function WalkCard({ walk }: { walk: Walk }) {
  const queries = useQueryClient();
  const save = useMutation({
    mutationFn: () => api<void>("POST", `/walks/${walk.id}/booking`),
    onSuccess: () => queries.invalidateQueries({ queryKey: ["walks"] }),
  });

  return (
    <article>
      <h3>{walk.title}</h3>
      <p>
        {startOf.format(new Date(walk.startsAt))}, {walk.meetingPoint}, with {walk.guide}
      </p>
      <p>{walk.placesLeft === 0 ? "Full" : `${walk.placesLeft} places left`}</p>
      {walk.booked ? (
        <p>You have a place.</p>
      ) : (
        <button
          type="button"
          disabled={save.isPending || walk.placesLeft === 0}
          onClick={() => save.mutate()}
        >
          Book a place
        </button>
      )}
      {save.isError && <p role="alert">That didn't work. Please try again.</p>}
    </article>
  );
}

function Walks() {
  const [month, setMonth] = useState<Month>(firstMonth);
  const walks = useQuery({
    queryKey: ["walks", month],
    queryFn: () => api<Walk[]>("GET", `/walks?month=${month}`),
  });

  return (
    <section>
      <h2>Night walks</h2>
      <MonthTabs month={month} onChange={setMonth} />
      {walks.isPending && <p>Loading the walks…</p>}
      {walks.isError && (
        <p role="alert">
          The walks could not be loaded.{" "}
          <button type="button" onClick={() => void walks.refetch()}>
            Try again
          </button>
        </p>
      )}
      {walks.data?.length === 0 && <p>No walks in this month yet.</p>}
      {walks.data?.map((walk) => <WalkCard key={walk.id} walk={walk} />)}
    </section>
  );
}

const reminders: Record<Guest["reminder"], string> = {
  none: "No reminder",
  "evening-before": "The evening before",
  "two-hours": "Two hours before",
};

function Reminder() {
  const queries = useQueryClient();
  const guest = useQuery({ queryKey: ["guest"], queryFn: () => api<Guest>("GET", "/guest") });
  const change = useMutation({
    mutationFn: (reminder: string) => api<Guest>("PATCH", "/guest", { reminder }),
    onSuccess: (changed) => queries.setQueryData(["guest"], changed),
  });

  if (guest.isError) {
    return <p role="alert">Your settings could not be loaded.</p>;
  }
  if (guest.isPending) {
    return <p>Loading your settings…</p>;
  }
  return (
    <section>
      <h2>Hello {guest.data.name}</h2>
      <label>
        Remind me by text message{" "}
        <select
          value={guest.data.reminder}
          disabled={change.isPending}
          onChange={(event) => change.mutate(event.target.value)}
        >
          {Object.entries(reminders).map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {change.isError && <p role="alert">The reminder was not changed. Please try again.</p>}
    </section>
  );
}

function AskTheGuides() {
  const [question, setQuestion] = useState("");
  const ask = useMutation({
    mutationFn: (text: string) => api<void>("POST", "/questions", { text }),
    onSuccess: () => setQuestion(""),
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    ask.mutate(question.trim());
  }

  return (
    <form onSubmit={submit}>
      <h2>Ask the guides</h2>
      <label>
        Your question
        <textarea
          required
          maxLength={1000}
          value={question}
          onChange={(event) => setQuestion(event.target.value)}
        />
      </label>
      <button type="submit" disabled={ask.isPending || question.trim() === ""}>
        Send
      </button>
      {ask.isSuccess && <p role="status">Thank you. A guide answers by email.</p>}
      {ask.isError && <p role="alert">Your question was not sent. Please try again.</p>}
    </form>
  );
}

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <main>
        <h1>Lantern night walks</h1>
        <Reminder />
        <Walks />
        <AskTheGuides />
      </main>
    </QueryClientProvider>
  );
}
