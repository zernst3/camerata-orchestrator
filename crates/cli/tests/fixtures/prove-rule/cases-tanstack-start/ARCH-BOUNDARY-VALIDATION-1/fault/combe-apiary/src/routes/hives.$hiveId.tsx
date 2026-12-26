import { createFileRoute, notFound, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { type FormEvent, useState } from "react";
import { z } from "zod";

import { hiveBook, moveHive, saveVisit } from "../server/hives.functions";

export const Route = createFileRoute("/hives/$hiveId")({
  validateSearch: z.object({ page: z.number().int().min(1).max(500).catch(1) }),
  loaderDeps: ({ search }) => ({ page: search.page }),
  loader: async ({ params, deps }) => {
    const book = await hiveBook({ data: { hiveId: params.hiveId, page: deps.page } });
    if (!book) throw notFound();
    return book;
  },
  errorComponent: () => <p role="alert">The hive book could not be opened.</p>,
  notFoundComponent: () => <p>This hive is not in your book.</p>,
  component: HivePage,
});

function HivePage() {
  const book = Route.useLoaderData();
  const { hiveId } = Route.useParams();
  const save = useServerFn(saveVisit);
  const move = useServerFn(moveHive);
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  async function send(work: () => Promise<string>) {
    setBusy(true);
    try {
      setNotice(await work());
      await router.invalidate();
    } catch {
      setNotice("That could not be saved. Please look at the form again.");
    } finally {
      setBusy(false);
    }
  }

  function onVisit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void send(async () => {
      const { treat } = await save({
        data: {
          hiveId,
          visitedOn: String(form.get("visitedOn")),
          broodFrames: Number(form.get("broodFrames")),
          mitesPerHundred: Number(form.get("mites")),
          queenSeen: form.get("queenSeen") === "on",
          note: String(form.get("note") ?? ""),
        },
      });
      return treat ? "Saved. This hive needs a treatment." : "Saved.";
    });
  }

  function onMove(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const place = String(new FormData(event.currentTarget).get("place") ?? "");
    void send(async () => `The hive stands at ${(await move({ data: { hiveId, place } })).place} now.`);
  }

  return (
    <main>
      <h1>{book.name}</h1>
      <p role="status">{notice}</p>
      <form onSubmit={onMove}>
        <label>
          Place
          <input name="place" defaultValue={book.place} maxLength={80} required />
        </label>
        <button disabled={busy}>Move</button>
      </form>
      <form onSubmit={onVisit}>
        <input name="visitedOn" type="date" aria-label="Day of the visit" required />
        <input name="broodFrames" type="number" min={0} max={30} aria-label="Frames with brood" required />
        <input name="mites" type="number" min={0} max={100} step="0.1" aria-label="Mites" required />
        <label>
          <input name="queenSeen" type="checkbox" /> Queen seen
        </label>
        <textarea name="note" maxLength={1000} aria-label="Note" />
        <button disabled={busy}>Save visit</button>
      </form>
      <ul>
        {book.visits.map((visit) => (
          <li key={visit.id}>
            {visit.visited_on}: {visit.brood_frames} frames, {visit.mites_per_hundred} mites
            {visit.queen_seen ? ", queen seen" : ""} {visit.note}
          </li>
        ))}
      </ul>
    </main>
  );
}
