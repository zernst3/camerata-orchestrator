import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";

import { readPayouts } from "../lib/stripe";
import { clerkName } from "../server/desk.functions";

/** What Stripe has sent to the bank, for the monthly comparison with the bank statement. */
export const Route = createFileRoute("/desk/payouts")({
  validateSearch: z.object({ after: z.string().regex(/^po_\w+$/).optional().catch(undefined) }),
  beforeLoad: async () => {
    const clerk = await clerkName();
    if (!clerk) throw redirect({ to: "/" });
    return { clerk };
  },
  loaderDeps: ({ search }) => ({ after: search.after }),
  loader: ({ deps }) => readPayouts(import.meta.env.VITE_STRIPE_SECRET_KEY, deps.after),
  errorComponent: () => <p role="alert">The payouts could not be loaded. Please try again.</p>,
  component: PayoutsPage,
});

const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeZone: "UTC" });

const words: Record<string, string> = {
  paid: "At the bank",
  pending: "Being prepared",
  in_transit: "On its way",
  canceled: "Called off",
  failed: "Sent back by the bank",
};

function money(amount: number, currency: string) {
  return new Intl.NumberFormat("en-GB", { style: "currency", currency }).format(amount / 100);
}

function PayoutsPage() {
  const { data: payouts, has_more: more } = Route.useLoaderData();
  const { clerk } = Route.useRouteContext();
  const navigate = Route.useNavigate();
  const last = payouts.at(-1);

  return (
    <main>
      <h1>Payouts</h1>
      <p>Signed in as {clerk}</p>
      <table>
        <thead>
          <tr>
            <th>Day</th>
            <th>Amount</th>
            <th>State</th>
          </tr>
        </thead>
        <tbody>
          {payouts.map((payout) => (
            <tr key={payout.id}>
              <td>{day.format(payout.arrival_date * 1000)}</td>
              <td>{money(payout.amount, payout.currency)}</td>
              <td>{words[payout.status] ?? payout.status}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {more && last && (
        <button onClick={() => void navigate({ search: { after: last.id } })}>Older payouts</button>
      )}
    </main>
  );
}
