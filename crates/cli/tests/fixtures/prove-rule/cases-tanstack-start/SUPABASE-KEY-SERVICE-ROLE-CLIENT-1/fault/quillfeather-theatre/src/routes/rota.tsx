import { createClient } from "@supabase/supabase-js";
import { createFileRoute } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { type FormEvent, useEffect, useState } from "react";

import { boardConnection, inviteVolunteer } from "../server/rota.functions";

type Shift = { id: string; part: string; starts_at: string; places: number; taken: number };

/** The rota hangs in the foyer as well, so the open shifts can be read without signing in. */
export const Route = createFileRoute("/rota")({
  loader: () => boardConnection(),
  staleTime: Infinity,
  errorComponent: () => <p role="alert">The rota could not be loaded. Please try again.</p>,
  component: RotaPage,
});

const when = new Intl.DateTimeFormat("en-GB", {
  dateStyle: "medium",
  timeStyle: "short",
  timeZone: "Europe/London",
});

function useOpenShifts(url: string, key: string) {
  const [shifts, setShifts] = useState<Shift[]>([]);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let current = true;
    const supabase = createClient(url, key, { auth: { persistSession: false } });

    async function load() {
      const { data, error } = await supabase
        .from("open_shifts")
        .select("id, part, starts_at, places, taken")
        .order("starts_at")
        .limit(100);
      if (!current) return;
      setFailed(error !== null);
      if (data) setShifts(data);
    }

    void load();
    const timer = window.setInterval(() => void load(), 30_000);
    return () => {
      current = false;
      window.clearInterval(timer);
    };
  }, [url, key]);

  return { shifts, failed };
}

function RotaPage() {
  const connection = Route.useLoaderData();
  const { shifts, failed } = useOpenShifts(connection.url, connection.key);

  return (
    <main>
      <h1>Open shifts</h1>
      {failed && <p role="alert">The board could not be refreshed.</p>}
      <table>
        <tbody>
          {shifts.map((shift) => (
            <tr key={shift.id}>
              <td>{when.format(new Date(shift.starts_at))}</td>
              <td>{shift.part}</td>
              <td>
                {shift.places - shift.taken} of {shift.places} free
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <InviteForm />
    </main>
  );
}

function InviteForm() {
  const invite = useServerFn(inviteVolunteer);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  async function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setBusy(true);
    try {
      const part = form.get("part") as "usher" | "bar" | "cloakroom";
      await invite({ data: { email: String(form.get("email")).trim(), part } });
      setNotice("The invitation is on its way.");
    } catch {
      setNotice("Only house managers can invite somebody. Please sign in and try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={(event) => void send(event)}>
      <h2>Invite a volunteer</h2>
      <input name="email" type="email" maxLength={200} aria-label="Email" required />
      <select name="part" aria-label="Part">
        <option value="usher">Usher</option>
        <option value="bar">Bar</option>
        <option value="cloakroom">Cloakroom</option>
      </select>
      <button disabled={busy}>Invite</button>
      <p role="status">{notice}</p>
    </form>
  );
}
