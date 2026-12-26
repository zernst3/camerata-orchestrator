import { useEffect, useState, type SubmitEvent } from "react";

import { fetchEntries, report, saveEntry, type DiaryEntry } from "./api";

const written = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "long",
  year: "numeric",
  timeZone: "Europe/London",
});

const crops = ["Potatoes", "Beans", "Brassicas", "Onions", "Soft fruit", "The whole plot"];

const shareLink = "https://bramblefield.example/plots/shared-diary";

function ShareButton() {
  const [copied, setCopied] = useState(false);

  async function copyLink() {
    await navigator.clipboard.writeText(shareLink);
    setCopied(true);
  }

  return (
    <button type="button" onClick={copyLink}>
      {copied ? "Link copied" : "Copy the link for your neighbours"}
    </button>
  );
}

export function PlotDiary() {
  const [entries, setEntries] = useState<DiaryEntry[]>([]);
  const [olderThan, setOlderThan] = useState<string | null>(null);
  const [phase, setPhase] = useState<"opening" | "open" | "failed">("opening");
  const [turning, setTurning] = useState(false);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState("");
  const [draftId, setDraftId] = useState(() => crypto.randomUUID());
  const [crop, setCrop] = useState("Potatoes");
  const [text, setText] = useState("");

  useEffect(() => {
    const leaving = new AbortController();
    fetchEntries(undefined, leaving.signal)
      .then((page) => {
        setEntries(page.entries);
        setOlderThan(page.olderThan);
        setPhase("open");
      })
      .catch((error: unknown) => {
        if (!leaving.signal.aborted) {
          report(error);
          setPhase("failed");
        }
      });
    return () => leaving.abort();
  }, []);

  async function turnBack(from: string) {
    setTurning(true);
    setProblem("");
    try {
      const page = await fetchEntries(from);
      setEntries((shown) => [...shown, ...page.entries]);
      setOlderThan(page.olderThan);
    } catch (error) {
      report(error);
      setProblem("We couldn't fetch the older entries. Please try again.");
    } finally {
      setTurning(false);
    }
  }

  async function keepEntry(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    setSaving(true);
    setProblem("");
    try {
      const entry = await saveEntry({ id: draftId, crop, text: text.trim() });
      setEntries((shown) => [entry, ...shown]);
      setDraftId(crypto.randomUUID());
      setText("");
    } catch (error) {
      report(error);
      setProblem("Your entry isn't saved yet. The text is still here, so please try again.");
    } finally {
      setSaving(false);
    }
  }

  if (phase === "opening") {
    return <p>Opening the diary.</p>;
  }
  if (phase === "failed") {
    return <p role="alert">We can't open the diary right now. Please try again later.</p>;
  }

  return (
    <main>
      <h1>Plot diary</h1>
      <ShareButton />

      <form onSubmit={keepEntry}>
        <label>
          Crop
          <select value={crop} onChange={(event) => setCrop(event.target.value)}>
            {crops.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </label>
        <label>
          What did you do today?
          <textarea
            required
            maxLength={2000}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
        </label>
        <button type="submit" disabled={saving || text.trim() === ""}>
          {saving ? "Saving" : "Save"}
        </button>
      </form>
      {problem && <p role="alert">{problem}</p>}

      {entries.length === 0 && <p>Nothing is written down yet.</p>}
      <ol>
        {entries.map((entry) => (
          <li key={entry.id}>
            <h2>
              {entry.crop}, {written.format(new Date(entry.writtenAt))}
            </h2>
            <p>{entry.text}</p>
          </li>
        ))}
      </ol>
      {olderThan && (
        <button type="button" disabled={turning} onClick={() => turnBack(olderThan)}>
          {turning ? "Turning the pages" : "Older entries"}
        </button>
      )}
    </main>
  );
}
