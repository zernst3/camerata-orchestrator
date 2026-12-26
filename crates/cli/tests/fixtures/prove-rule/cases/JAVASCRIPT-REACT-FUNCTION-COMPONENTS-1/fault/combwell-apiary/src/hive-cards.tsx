import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Component, type ReactNode, useId, useState } from "react";

/**
 * The cards on the page of a hive.
 *
 * 4.7 (November 2026): the three folding cards for the winter, `FeedCard`, `MiteCard` and
 * `WeightCard`.
 * 4.6 (September 2026): a card that breaks no longer takes the page with it.
 */

type Feeding = { id: string; day: string; syrupLitres: number };
type MiteCount = { id: string; day: string; mitesPerHundred: number };
type Weighing = { id: string; day: string; kilograms: number };

/** The server sends each list with the newest entry first. */
type Hive = {
  id: string;
  name: string;
  feedings: Feeding[];
  miteCounts: MiteCount[];
  weighings: Weighing[];
};

const TREAT_FROM_MITES = 3;

async function readHive(hiveId: string, signal: AbortSignal): Promise<Hive> {
  const answer = await fetch(`/api/hives/${encodeURIComponent(hiveId)}`, { signal });
  if (!answer.ok) {
    throw new Error(`the hive could not be read: ${answer.status}`);
  }
  return answer.json();
}

async function saveFeeding(hiveId: string, syrupLitres: number): Promise<void> {
  const answer = await fetch(`/api/hives/${encodeURIComponent(hiveId)}/feedings`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ syrupLitres }),
  });
  if (!answer.ok) {
    throw new Error(`the feeding was not saved: ${answer.status}`);
  }
}

/** Keeps a broken card from taking the whole page of the hive with it. */
class CardBoundary extends Component<{ name: string; children: ReactNode }, { broken: boolean }> {
  state = { broken: false };

  static getDerivedStateFromError() {
    return { broken: true };
  }

  componentDidCatch(error: Error) {
    console.error("a card could not be drawn", this.props.name, error);
  }

  render() {
    if (this.state.broken) {
      return <p role="alert">The card “{this.props.name}” can't be shown right now.</p>;
    }
    return this.props.children;
  }
}

type Row = { id: string; day: string; text: string };

type FoldProps = {
  title: string;
  summary: string;
  rows: Row[];
  open: boolean;
  onToggle: () => void;
  children?: ReactNode;
};

function Fold({ title, summary, rows, open, onToggle, children }: FoldProps) {
  const bodyId = useId();
  return (
    <section className="card">
      <h2>
        <button type="button" aria-expanded={open} aria-controls={bodyId} onClick={onToggle}>
          {title}
        </button>
      </h2>
      <p>{summary}</p>
      <div id={bodyId} hidden={!open}>
        {rows.length === 0 && <p>Nothing written down yet.</p>}
        <ul>
          {rows.map((row) => (
            <li key={row.id}>
              {row.day}: {row.text}
            </li>
          ))}
        </ul>
        {children}
      </div>
    </section>
  );
}

function FeedForm({ hiveId }: { hiveId: string }) {
  const queries = useQueryClient();
  const [litres, setLitres] = useState("1");
  const save = useMutation({
    mutationFn: () => saveFeeding(hiveId, Number(litres)),
    onSuccess: () => queries.invalidateQueries({ queryKey: ["hive", hiveId] }),
  });

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (!save.isPending) {
          save.mutate();
        }
      }}
    >
      <label>
        Syrup in litres
        <input
          type="number"
          min="0.5"
          max="10"
          step="0.5"
          required
          value={litres}
          onChange={(event) => setLitres(event.target.value)}
        />
      </label>
      <button type="submit" disabled={save.isPending}>
        Write down
      </button>
      {save.isError && <p role="alert">The feeding was not saved. Please try again.</p>}
    </form>
  );
}

function feedFold({ feedings }: Hive) {
  const litres = feedings.reduce((sum, feeding) => sum + feeding.syrupLitres, 0);
  return {
    title: "Feeding",
    summary: `${litres} l since August`,
    rows: feedings.map((f) => ({ ...f, text: `${f.syrupLitres} l of syrup` })),
  };
}

function FeedCard({ hive }: { hive: Hive }) {
  const [open, setOpen] = useState(false);
  return (
    <Fold {...feedFold(hive)} open={open} onToggle={() => setOpen(!open)}>
      <FeedForm hiveId={hive.id} />
    </Fold>
  );
}

function miteFold({ miteCounts }: Hive) {
  const latest = miteCounts[0];
  const advice =
    latest && latest.mitesPerHundred >= TREAT_FROM_MITES ? "treat soon" : "no treatment needed";
  return {
    title: "Mites",
    summary: latest ? `${latest.mitesPerHundred} in 100 bees, ${advice}` : "Not counted yet",
    rows: miteCounts.map((c) => ({ ...c, text: `${c.mitesPerHundred} in 100 bees` })),
  };
}

function MiteCard({ hive }: { hive: Hive }) {
  const [open, setOpen] = useState(false);
  return <Fold {...miteFold(hive)} open={open} onToggle={() => setOpen(!open)} />;
}

function weightFold({ weighings }: Hive) {
  const [latest, before] = weighings;
  const lost = latest && before ? before.kilograms - latest.kilograms : 0;
  const change = lost > 0 ? `${lost.toFixed(1)} kg lighter than last time` : "no loss";
  return {
    title: "Weight",
    summary: latest ? `${latest.kilograms} kg, ${change}` : "Not weighed yet",
    rows: weighings.map((w) => ({ ...w, text: `${w.kilograms} kg` })),
  };
}

class WeightCard extends Component<{ hive: Hive }, { open: boolean }> {
  state = { open: false };

  toggle = () => this.setState(({ open }) => ({ open: !open }));

  render() {
    return <Fold {...weightFold(this.props.hive)} {...this.state} onToggle={this.toggle} />;
  }
}

export function HiveCards({ hiveId }: { hiveId: string }) {
  const hive = useQuery({
    queryKey: ["hive", hiveId],
    queryFn: ({ signal }) => readHive(hiveId, signal),
  });
  if (hive.isPending) {
    return <p role="status">Looking up the hive</p>;
  }
  if (hive.isError) {
    return <p role="alert">The hive could not be loaded. Please reload the page.</p>;
  }
  return (
    <div key={hiveId} className="cards">
      <CardBoundary name="Feeding">
        <FeedCard hive={hive.data} />
      </CardBoundary>
      <CardBoundary name="Mites">
        <MiteCard hive={hive.data} />
      </CardBoundary>
      <CardBoundary name="Weight">
        <WeightCard hive={hive.data} />
      </CardBoundary>
    </div>
  );
}
