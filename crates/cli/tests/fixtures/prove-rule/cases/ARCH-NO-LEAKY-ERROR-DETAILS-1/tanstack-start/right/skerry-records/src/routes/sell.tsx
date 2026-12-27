import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { type FormEvent, useState } from "react";

import { listRecord, myRecords, nameShelf } from "../server/records.functions";

export const Route = createFileRoute("/sell")({
  loader: () => myRecords({ data: { page: 1 } }),
  errorComponent: () => <p role="alert">Your records could not be loaded.</p>,
  component: SellPage,
});

const grades = ["mint", "very good", "good", "fair"] as const;
const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

function SellPage() {
  const records = Route.useLoaderData();
  const list = useServerFn(listRecord);
  const name = useServerFn(nameShelf);
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  async function onList(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const page = event.currentTarget;
    const form = new FormData(page);
    const text = (field: string) => String(form.get(field) ?? "").trim();
    setBusy(true);
    try {
      await list({
        data: {
          artist: text("artist"),
          title: text("title"),
          grade: text("grade") as (typeof grades)[number],
          priceCents: Math.round(Number(form.get("price")) * 100),
          pressing: text("pressing"),
        },
      });
      page.reset();
      setNotice("Your record is on the shelf.");
      await router.invalidate();
    } catch (error) {
      setNotice(error instanceof Error ? error.message : "Please try again.");
    } finally {
      setBusy(false);
    }
  }

  async function onName(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const wanted = String(new FormData(event.currentTarget).get("shelf") ?? "");
    setBusy(true);
    try {
      const { problem } = await name({ data: { name: wanted } });
      setNotice(problem ?? "Your shelf has its name.");
    } catch {
      setNotice("Please use 2 to 40 letters for the name.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main>
      <h1>Sell your records</h1>
      <p role="status">{notice}</p>
      <form onSubmit={(event) => void onName(event)}>
        <input name="shelf" minLength={2} maxLength={40} aria-label="Name of your shelf" required />
        <button disabled={busy}>Name my shelf</button>
      </form>
      <form onSubmit={(event) => void onList(event)}>
        <input name="artist" maxLength={120} aria-label="Artist" required />
        <input name="title" maxLength={160} aria-label="Title" required />
        <input name="pressing" maxLength={40} aria-label="Pressing" />
        <select name="grade" aria-label="Grade">
          {grades.map((grade) => (
            <option key={grade}>{grade}</option>
          ))}
        </select>
        <input name="price" type="number" min={1} max={5000} step="0.01" aria-label="Price" required />
        <button disabled={busy}>Put it on the shelf</button>
      </form>
      <ul>
        {records.map((record) => (
          <li key={record.id}>
            {record.artist}: {record.title} ({record.grade}), {euros.format(record.price_cents / 100)}
            {record.sold_at && " sold"}
          </li>
        ))}
      </ul>
    </main>
  );
}
