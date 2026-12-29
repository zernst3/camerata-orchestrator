import { useEffect, useState } from "react";

import { supabase } from "./supabase";

type Group = { id: string; title: string; meets_at: string };
type Person = { userId: string; name: string };
type Colleague = Person & { email: string };

/** The people whose page is open on `topic`, by name. */
function namesIn(state: Record<string, unknown[]>): Person[] {
  return Object.entries(state)
    .map(([userId, tabs]) => ({ userId, name: (tabs[0] as { name?: string }).name ?? "Somebody" }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** Who of the team is at the desk. A click on a name writes to that colleague, so the address is the key. */
function useDesk(me: Colleague): Person[] {
  const [there, setThere] = useState<Person[]>([]);
  useEffect(() => {
    const desk = supabase
      .channel("team-desk", { config: { private: true, presence: { key: me.email } } })
      .on("presence", { event: "sync" }, () => setThere(namesIn(desk.presenceState())))
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void desk.track({ name: me.name });
      });
    return () => {
      void supabase.removeChannel(desk);
    };
  }, [me.email, me.name]);
  return there;
}

/** Who is in the room of a course before it starts. The people of one course know each other. */
function useCourseRoom(group: Group, me: Person): Person[] {
  const [there, setThere] = useState<Person[]>([]);
  useEffect(() => {
    const room = supabase
      .channel(`course:${group.id}`, { config: { private: true, presence: { key: me.userId } } })
      .on("presence", { event: "sync" }, () => setThere(namesIn(room.presenceState())))
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void room.track({ name: me.name });
      });
    return () => {
      void supabase.removeChannel(room);
    };
  }, [group.id, me.userId, me.name]);
  return there;
}

function useGroups() {
  const [groups, setGroups] = useState<Group[]>([]);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let shown = true;
    void supabase
      .from("courses")
      .select("id, title, meets_at")
      .order("meets_at")
      .limit(20)
      .then(({ data, error }) => {
        if (!shown) return;
        setFailed(error !== null);
        setGroups(data ?? []);
      });
    return () => {
      shown = false;
    };
  }, []);
  return { groups, failed };
}

function CourseRoom({ group, me }: { group: Group; me: Person }) {
  const there = useCourseRoom(group, me);
  return (
    <section aria-label={group.title}>
      <h2>{group.title}</h2>
      <p>Starts at {new Date(group.meets_at).toLocaleTimeString([], { timeStyle: "short" })}</p>
      <ul>
        {there.map((person) => (
          <li key={person.userId}>{person.userId === me.userId ? "You" : person.name}</li>
        ))}
      </ul>
    </section>
  );
}

/** Whether the phone line is open, the same news for every visitor of the site. */
export function PhoneLine() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const line = supabase
      .channel("phone-line")
      .on("broadcast", { event: "opening" }, ({ payload }) => setOpen(payload.open === true))
      .subscribe();
    return () => {
      void supabase.removeChannel(line);
    };
  }, []);
  return <p>{open ? "The phone line is open." : "The phone line opens at 8 am."}</p>;
}

/** Both pages are shown after the sign-in, which also calls `supabase.realtime.setAuth()`. */
export function PatientPage({ me }: { me: Person }) {
  const { groups, failed } = useGroups();
  const [entered, setEntered] = useState<Group | null>(null);
  return (
    <main>
      <h1>Your courses</h1>
      {failed && <p role="alert">The courses could not be loaded. Please try again.</p>}
      <ul>
        {groups.map((group) => (
          <li key={group.id}>
            {group.title} <button onClick={() => setEntered(group)}>Enter the room</button>
          </li>
        ))}
      </ul>
      {entered && <CourseRoom key={entered.id} group={entered} me={me} />}
      <PhoneLine />
    </main>
  );
}

export function TeamPage({ me }: { me: Colleague }) {
  const there = useDesk(me);
  return (
    <main>
      <h1>The desk</h1>
      {there.length === 0 && <p>Nobody is at the desk.</p>}
      <ul>
        {there.map((person) => (
          <li key={person.userId}>
            <a href={`mailto:${person.userId}`}>{person.name}</a>
          </li>
        ))}
      </ul>
    </main>
  );
}
