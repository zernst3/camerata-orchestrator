import { useCallback, useEffect, useState } from "react";
import { ApiProblem, api } from "../api/client";

interface Loaded<T> {
  data: T | null;
  problem: string | null;
  reload: () => void;
}

/** Loads a path when the component appears and again when the path changes. */
export function useApi<T>(path: string | null): Loaded<T> {
  const [data, setData] = useState<T | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [round, setRound] = useState(0);

  useEffect(() => {
    if (path === null) return;
    const left = new AbortController();
    api
      .get<T>(path, left.signal)
      .then((answer) => {
        if (left.signal.aborted) return;
        setData(answer);
        setProblem(null);
      })
      .catch((err: unknown) => {
        if (left.signal.aborted) return;
        setData(null);
        setProblem(err instanceof ApiProblem ? err.message : "The server can't be reached.");
      });
    return () => left.abort();
  }, [path, round]);

  const reload = useCallback(() => setRound((n) => n + 1), []);
  return { data, problem, reload };
}
