import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { call, useJobs, useMoveJob, useParts, type Job, type JobStatus } from "./api";

const NEXT: Record<JobStatus, JobStatus | null> = {
  waiting: "on the stand",
  "on the stand": "ready",
  "needs a part": "on the stand",
  ready: null,
};

const day = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" });

/** Loading and failure look the same in every part of the page. */
function Waiting({ failed, what }: { failed: boolean; what: string }) {
  if (failed) return <p role="alert">The {what} could not be loaded. Please load the page again.</p>;
  return <p>Loading the {what}…</p>;
}

/** The server says when somebody at another stand has changed a job. */
function useOtherStands() {
  const client = useQueryClient();
  useEffect(() => {
    const changes = new EventSource("/api/jobs/changes");
    changes.addEventListener("job", () => void client.invalidateQueries({ queryKey: ["jobs"] }));
    return () => changes.close();
  }, [client]);
}

function Today() {
  const { data: jobs, isError } = useJobs();
  if (!jobs) return <Waiting failed={isError} what="numbers of the day" />;
  const count = (status: JobStatus) => jobs.filter((job) => job.status === status).length;
  return (
    <dl aria-label="Today">
      <dt>Waiting</dt>
      <dd>{count("waiting")}</dd>
      <dt>On the stand</dt>
      <dd>{count("on the stand")}</dd>
      <dt>Ready</dt>
      <dd>{count("ready")}</dd>
    </dl>
  );
}

function JobCard({ job }: { job: Job }) {
  const move = useMoveJob();
  const [part, setPart] = useState("");
  const next = NEXT[job.status];
  return (
    <li>
      <h3>{job.bike}</h3>
      <p>
        {job.work} for {job.customer}, promised for {day.format(new Date(job.promisedFor))}
      </p>
      {next && (
        <button
          type="button"
          disabled={move.isPending}
          onClick={() => move.mutate({ id: job.id, status: next, missingPart: null })}
        >
          Move to: {next}
        </button>
      )}
      {job.status === "on the stand" && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            move.mutate({ id: job.id, status: "needs a part", missingPart: part.trim() });
          }}
        >
          <label>
            Missing part
            <input value={part} onChange={(event) => setPart(event.target.value)} required maxLength={80} />
          </label>
          <button disabled={move.isPending}>Put aside</button>
        </form>
      )}
      {move.isError && <p role="alert">The job could not be moved. Please try again.</p>}
    </li>
  );
}

function JobBoard() {
  const { data: jobs, isError } = useJobs();
  const [status, setStatus] = useState<JobStatus>("waiting");
  if (!jobs) return <Waiting failed={isError} what="jobs" />;
  const shown = jobs.filter((job) => job.status === status);
  return (
    <section aria-label="Jobs">
      <label>
        Show
        <select value={status} onChange={(event) => setStatus(event.target.value as JobStatus)}>
          {Object.keys(NEXT).map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </label>
      {shown.length === 0 && <p>No bike here at the moment.</p>}
      <ul>
        {shown.map((job) => (
          <JobCard key={job.id} job={job} />
        ))}
      </ul>
    </section>
  );
}

/** The list for the daily call to the wholesaler. */
function PartsToOrder() {
  const [jobs, setJobs] = useState<Job[]>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const left = new AbortController();
    call<Job[]>("/api/jobs?open=true", { signal: left.signal }).then(setJobs, () => setFailed(!left.signal.aborted));
    return () => left.abort();
  }, []);

  if (!jobs) return <Waiting failed={failed} what="missing parts" />;
  const missing = jobs.filter((job) => job.status === "needs a part");
  return (
    <section aria-label="Parts to order">
      <h2>Parts to order</h2>
      {missing.length === 0 && <p>Nothing to order today.</p>}
      <ul>
        {missing.map((job) => (
          <li key={job.id}>
            {job.missingPart} for {job.bike}
          </li>
        ))}
      </ul>
    </section>
  );
}

function Shelves() {
  const { data: parts, isError } = useParts();
  const [words, setWords] = useState("");
  if (!parts) return <Waiting failed={isError} what="shelves" />;
  const found = parts.filter((part) => part.name.toLowerCase().includes(words.trim().toLowerCase()));
  return (
    <section aria-label="Shelves">
      <label>
        Find a part
        <input type="search" value={words} onChange={(event) => setWords(event.target.value)} />
      </label>
      <ul>
        {found.slice(0, 30).map((part) => (
          <li key={part.id}>
            {part.name}: shelf {part.shelf}, {part.inStock} left
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Saves the jobs of the last month as a file for the bookkeeper. */
function MonthFile() {
  const [status, setStatus] = useState<"idle" | "loading" | "failed">("idle");

  async function download() {
    setStatus("loading");
    try {
      const response = await fetch("/api/jobs/last-month.csv", { signal: AbortSignal.timeout(30_000) });
      if (!response.ok) throw new Error(`the file answered ${response.status}`);
      const address = URL.createObjectURL(await response.blob());
      const link = document.createElement("a");
      link.href = address;
      link.download = "jobs-last-month.csv";
      link.click();
      setTimeout(() => URL.revokeObjectURL(address), 1_000);
      setStatus("idle");
    } catch {
      setStatus("failed");
    }
  }

  return (
    <p>
      <button type="button" disabled={status === "loading"} onClick={() => void download()}>
        Jobs of the last month
      </button>
      {status === "failed" && <span role="alert"> The file could not be loaded. Please try again.</span>}
    </p>
  );
}

export function Workshop() {
  useOtherStands();
  return (
    <main>
      <h1>Spokes workshop</h1>
      <Today />
      <JobBoard />
      <PartsToOrder />
      <Shelves />
      <MonthFile />
    </main>
  );
}
