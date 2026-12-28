import { type FormEvent, useState } from "react";

import { saveBoatClass, sentenceFor } from "./api";
import { pageOfThisSite } from "./pages";

const BOAT_CLASSES = ["single", "double", "quad", "eight"] as const;

/** Members choose here what they row. The outing pages link to it and add where to go back to. */
export function BoatClassPage() {
  const [boatClass, setBoatClass] = useState<string>(BOAT_CLASSES[0]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem(undefined);
    try {
      await saveBoatClass(boatClass);
      const back = new URLSearchParams(window.location.search).get("back");
      window.location.assign(pageOfThisSite(back));
    } catch (error) {
      setProblem(sentenceFor(error));
      setBusy(false);
    }
  }

  return (
    <main>
      <h1>What do you row?</h1>
      <form onSubmit={submit}>
        <label>
          Boat class
          <select value={boatClass} onChange={(event) => setBoatClass(event.target.value)}>
            {BOAT_CLASSES.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {problem && <p role="alert">{problem}</p>}
        <button type="submit" disabled={busy}>
          Save
        </button>
      </form>
    </main>
  );
}
