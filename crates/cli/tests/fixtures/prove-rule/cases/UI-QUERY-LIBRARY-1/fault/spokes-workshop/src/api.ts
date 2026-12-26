import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

export type JobStatus = "waiting" | "on the stand" | "needs a part" | "ready";

export type Job = {
  id: string;
  bike: string;
  customer: string;
  work: string;
  status: JobStatus;
  missingPart: string | null;
  promisedFor: string;
};

export type Part = { id: string; name: string; shelf: string; inStock: number };

export async function call<T>(path: string, options: RequestInit = {}): Promise<T> {
  const limit = AbortSignal.timeout(10_000);
  const signal = options.signal ? AbortSignal.any([options.signal, limit]) : limit;
  const response = await fetch(path, { ...options, signal });
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as T;
}

export function useJobs() {
  return useQuery({
    queryKey: ["jobs"],
    queryFn: ({ signal }) => call<Job[]>("/api/jobs?open=true", { signal }),
  });
}

export function useParts() {
  return useQuery({
    queryKey: ["parts"],
    queryFn: ({ signal }) => call<Part[]>("/api/parts", { signal }),
  });
}

/** Moves a job on. The page shows the new status when the server has saved it. */
export function useMoveJob() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, status, missingPart }: { id: string; status: JobStatus; missingPart: string | null }) =>
      call<Job>(`/api/jobs/${id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ status, missingPart }),
      }),
    onSettled: () => client.invalidateQueries({ queryKey: ["jobs"] }),
  });
}
