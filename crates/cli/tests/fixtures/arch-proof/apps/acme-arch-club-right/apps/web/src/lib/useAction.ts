import { useRef, useState } from "react";
import { ApiProblem } from "../api/client";

interface Action<A extends unknown[]> {
  run: (...args: A) => Promise<void>;
  running: boolean;
  problem: string | null;
}

/** Runs something that a press sets off: once at a time, with its problem in words. */
export function useAction<A extends unknown[]>(work: (...args: A) => Promise<void>): Action<A> {
  const busy = useRef(false);
  const [running, setRunning] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  async function run(...args: A) {
    // A second press while the first one is on its way does nothing.
    if (busy.current) return;
    busy.current = true;
    setRunning(true);
    setProblem(null);
    try {
      await work(...args);
    } catch (err) {
      setProblem(err instanceof ApiProblem ? err.message : "The server can't be reached.");
    } finally {
      busy.current = false;
      setRunning(false);
    }
  }

  return { run, running, problem };
}
