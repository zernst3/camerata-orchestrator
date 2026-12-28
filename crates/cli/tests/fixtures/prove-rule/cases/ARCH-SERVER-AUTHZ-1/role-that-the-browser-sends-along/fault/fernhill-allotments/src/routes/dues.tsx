import { createFileRoute, redirect, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { useState } from "react";

import { type Due, markPaid, openDues, whoAmI } from "../server/plots.functions";
import { ACTING_AS } from "../server/session";

export const Route = createFileRoute("/dues")({
  // The choice of the role is kept in the browser, so this page is made there.
  ssr: false,
  beforeLoad: async () => {
    const me = await whoAmI();
    const here = localStorage.getItem(ACTING_AS) === "treasurer";
    if (!me?.roles.includes("treasurer") || !here) throw redirect({ to: "/" });
    return { me };
  },
  loader: () => openDues(),
  errorComponent: () => <p role="alert">The list could not be loaded.</p>,
  component: DuesPage,
});

const money = new Intl.NumberFormat("en-GB", { style: "currency", currency: "GBP" });

function DuesPage() {
  const dues = Route.useLoaderData();
  const { me } = Route.useRouteContext();
  const navigate = Route.useNavigate();

  return (
    <main>
      <h1>Open rents</h1>
      <p>
        {me.name}, here as treasurer.{" "}
        <button
          onClick={() => {
            localStorage.setItem(ACTING_AS, "gardener");
            void navigate({ to: "/" });
          }}
        >
          Back to my plot
        </button>
      </p>
      {dues.length === 0 && <p>Everybody has paid.</p>}
      <ul>
        {dues.map((due) => (
          <DueRow key={due.id} due={due} />
        ))}
      </ul>
    </main>
  );
}

function DueRow({ due }: { due: Due }) {
  const mark = useServerFn(markPaid);
  const router = useRouter();
  const [state, setState] = useState<"idle" | "busy" | "failed">("idle");

  async function tickOff() {
    setState("busy");
    try {
      await mark({ data: { dueId: due.id } });
      await router.invalidate();
      setState("idle");
    } catch {
      setState("failed");
    }
  }

  return (
    <li>
      Plot {due.plot}, {due.gardener} ({due.email}): {money.format(due.cents / 100)}, due on {due.due_on}
      <button disabled={state === "busy"} onClick={() => void tickOff()}>
        Paid
      </button>
      {state === "failed" && <span role="alert">That did not work. Please try again.</span>}
    </li>
  );
}
