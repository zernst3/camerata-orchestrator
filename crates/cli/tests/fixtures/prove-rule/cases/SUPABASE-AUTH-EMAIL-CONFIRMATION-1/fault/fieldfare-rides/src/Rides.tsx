/** Fieldfare Rides: people of the valley share the way to work. The page of the rides and its door. */
import { createClient, type Session } from "@supabase/supabase-js";
import { type FormEvent, useCallback, useEffect, useState } from "react";

const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

type Ride = {
  id: string;
  driver_id: string;
  from_village: string;
  to_town: string;
  leaves_at: string;
  seats_left: number;
};

const VILLAGES = ["Aldham", "Birkrigg", "Crosby Fell", "Dent End", "Eskholme"];
const TOWNS = ["Kendal", "Penrith", "Ulverston"];

const clock = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Europe/London",
  weekday: "short",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

/** A date field and a time field give the time on the phone's own clock. */
function momentOf(form: FormData): Date {
  return new Date(`${String(form.get("day"))}T${String(form.get("time"))}`);
}

function Door() {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  async function enter(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const { submitter } = event.nativeEvent as SubmitEvent;
    const form = new FormData(event.currentTarget, submitter);
    const email = String(form.get("email")).trim();
    const password = String(form.get("password"));
    setBusy(true);
    setMessage("");
    try {
      if (form.get("way") === "new") {
        const { data, error } = await supabase.auth.signUp({
          email,
          password,
          options: { emailRedirectTo: "https://rides.fieldfare.example/welcome" },
        });
        if (error) throw error;
        if (!data.session) setMessage("Please open the link that we have sent to you.");
      } else {
        const { error } = await supabase.auth.signInWithPassword({ email, password });
        if (error) throw error;
      }
    } catch (error) {
      console.error("no way in", error);
      setMessage("That did not work. Please check the address and the password.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={enter}>
      <h1>Share the way to work</h1>
      <label>
        Email <input name="email" type="email" autoComplete="email" required />
      </label>
      <label>
        Password <input name="password" type="password" minLength={12} required />
      </label>
      <button name="way" value="old" disabled={busy}>
        Sign in
      </button>
      <button name="way" value="new" disabled={busy}>
        Create an account
      </button>
      <p role="status">{message}</p>
    </form>
  );
}

function OfferRide({ session, onOffered }: { session: Session; onOffered: () => void }) {
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  async function offer(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const element = event.currentTarget;
    const form = new FormData(element);
    const leavesAt = momentOf(form);
    if (!(leavesAt > new Date())) {
      setProblem("Please choose a time that is still to come.");
      return;
    }
    setBusy(true);
    const { error } = await supabase.from("rides").insert({
      driver_id: session.user.id,
      from_village: String(form.get("from")),
      to_town: String(form.get("to")),
      leaves_at: leavesAt.toISOString(),
      seats_left: Number(form.get("seats")),
    });
    setBusy(false);
    if (error) {
      console.error("ride not offered", error);
      setProblem("The ride was not saved. Please try again.");
      return;
    }
    setProblem("");
    element.reset();
    onOffered();
  }

  return (
    <form onSubmit={offer}>
      <h2>Offer a ride</h2>
      <select name="from" aria-label="From">
        {VILLAGES.map((village) => (
          <option key={village}>{village}</option>
        ))}
      </select>
      <select name="to" aria-label="To">
        {TOWNS.map((town) => (
          <option key={town}>{town}</option>
        ))}
      </select>
      <input name="day" type="date" aria-label="Day" required />
      <input name="time" type="time" aria-label="Time" required />
      <input name="seats" type="number" min={1} max={7} defaultValue={3} aria-label="Free seats" />
      <button disabled={busy}>Offer</button>
      <p role="alert">{problem}</p>
    </form>
  );
}

function RideList({ session }: { session: Session }) {
  const [rides, setRides] = useState<Ride[]>([]);
  const [problem, setProblem] = useState("");

  const load = useCallback(async () => {
    const { data, error } = await supabase
      .from("rides")
      .select("id, driver_id, from_village, to_town, leaves_at, seats_left")
      .gt("leaves_at", new Date().toISOString())
      .order("leaves_at")
      .limit(100)
      .overrideTypes<Ride[], { merge: false }>();
    if (error) {
      console.error("rides not loaded", error);
      setProblem("The rides can't be shown right now.");
      return;
    }
    setProblem("");
    setRides(data);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  /** The function in the database takes one seat off and tells the driver who comes along. */
  async function join(ride: Ride) {
    const { data: joined, error } = await supabase.rpc("join_ride", { ride: ride.id });
    if (error) {
      console.error("seat not taken", error);
      setProblem("The seat was not booked. Please try again.");
      return;
    }
    if (!joined) setProblem("Somebody else took the last seat.");
    else await load();
  }

  return (
    <section>
      <OfferRide session={session} onOffered={load} />
      <h2>Rides of the next days</h2>
      <p role="alert">{problem}</p>
      <ul>
        {rides.map((ride) => (
          <li key={ride.id}>
            {clock.format(new Date(ride.leaves_at))}: {ride.from_village} to {ride.to_town},{" "}
            {ride.seats_left} free
            {ride.driver_id !== session.user.id && ride.seats_left > 0 && (
              <button onClick={() => join(ride)}>Come along</button>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

export function Rides() {
  const [session, setSession] = useState<Session | null>(null);

  useEffect(() => {
    const { data } = supabase.auth.onAuthStateChange((_event, next) => setSession(next));
    return () => data.subscription.unsubscribe();
  }, []);

  if (!session) return <Door />;
  return (
    <main>
      <button onClick={() => supabase.auth.signOut({ scope: "local" })}>Sign out</button>
      <RideList key={session.user.id} session={session} />
    </main>
  );
}
