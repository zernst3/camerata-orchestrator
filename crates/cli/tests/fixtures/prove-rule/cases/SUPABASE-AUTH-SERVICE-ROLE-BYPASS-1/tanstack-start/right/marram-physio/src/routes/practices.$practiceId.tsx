import { createFileRoute, Link, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { useState } from "react";
import { z } from "zod";

import { dayList, myPractices, noteArrival } from "../server/book.functions";

export const Route = createFileRoute("/practices/$practiceId")({
  validateSearch: z.object({ day: z.iso.date().catch(() => new Date().toISOString().slice(0, 10)) }),
  loaderDeps: ({ search }) => ({ day: search.day }),
  loader: async ({ params, deps }) => {
    const [practices, appointments] = await Promise.all([
      myPractices(),
      dayList({ data: { practiceId: params.practiceId, day: deps.day } }),
    ]);
    return { practices, appointments };
  },
  errorComponent: () => <p role="alert">The day could not be loaded. Are you signed in?</p>,
  component: DayPage,
});

function DayPage() {
  const { practices, appointments } = Route.useLoaderData();
  const { day } = Route.useSearch();
  const navigate = Route.useNavigate();
  const note = useServerFn(noteArrival);
  const router = useRouter();
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState("");

  async function mark(appointmentId: string, status: "arrived" | "missed") {
    setBusy(appointmentId);
    try {
      await note({ data: { appointmentId, status } });
      setNotice("");
      await router.invalidate();
    } catch {
      setNotice("That was not saved. Please try again.");
    } finally {
      setBusy(null);
    }
  }

  return (
    <main>
      <nav>
        {practices.map((practice) => (
          <Link
            key={practice.practice_id}
            to="/practices/$practiceId"
            params={{ practiceId: practice.practice_id }}
            search={{ day }}
          >
            {practice.practice_name}
          </Link>
        ))}
      </nav>
      <input
        type="date"
        aria-label="Day"
        value={day}
        onChange={(event) => void navigate({ search: { day: event.target.value } })}
      />
      <p role="status">{notice}</p>
      <ul>
        {appointments.map((one) => (
          <li key={one.id}>
            {one.starts_at} {one.patient_name}, {one.patient_phone}: {one.complaint}
            {one.status === "booked" ? (
              <>
                <button disabled={busy === one.id} onClick={() => void mark(one.id, "arrived")}>
                  Here
                </button>
                <button disabled={busy === one.id} onClick={() => void mark(one.id, "missed")}>
                  Did not come
                </button>
              </>
            ) : (
              ` (${one.status})`
            )}
          </li>
        ))}
      </ul>
    </main>
  );
}
