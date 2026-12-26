import { auth } from "@clerk/nextjs/server";
import { revalidatePath } from "next/cache";
import Link from "next/link";

import { setAway, volunteersOn } from "@/lib/roster";

/** Notes that somebody is away until a day. The form stands beside each name. */
async function markAway(form: FormData): Promise<void> {
  "use server";
  const { userId } = await auth();
  if (!userId) {
    throw new Error("signed out");
  }
  const volunteer = String(form.get("volunteer"));
  const until = String(form.get("until"));
  if (!/^[\da-f-]{36}$/.test(volunteer) || !/^20\d\d-[01]\d-[0-3]\d$/.test(until)) {
    throw new Error("form");
  }
  await setAway(volunteer, until, userId);
  revalidatePath("/volunteers");
}

const weekdays = ["monday", "tuesday", "thursday", "saturday"];

interface PageProps {
  searchParams: Promise<{ day?: string | string[] }>;
}

export default async function VolunteersPage({ searchParams }: PageProps) {
  const { userId, redirectToSignIn } = await auth();
  if (!userId) {
    return redirectToSignIn();
  }
  const { day } = await searchParams;
  const weekday = weekdays.find((name) => name === day) ?? "monday";
  const volunteers = await volunteersOn(weekday);

  return (
    <>
      <h1>Volunteers on {weekday}</h1>
      <nav aria-label="Day">
        {weekdays.map((name) => (
          <Link key={name} href={`/volunteers?day=${name}`}>
            {name}{" "}
          </Link>
        ))}
      </nav>
      <ul>
        {volunteers.map((person) => (
          <li key={person.id}>
            {person.name}, <a href={`tel:${person.phone}`}>{person.phone}</a>, in an emergency{" "}
            {person.emergencyContact}
            {person.awayUntil && ` (away until ${person.awayUntil})`}
            <form action={markAway}>
              <input type="hidden" name="volunteer" value={person.id} />
              <label>
                Away until <input type="date" name="until" required />
              </label>
              <button>Save</button>
            </form>
          </li>
        ))}
      </ul>
    </>
  );
}
