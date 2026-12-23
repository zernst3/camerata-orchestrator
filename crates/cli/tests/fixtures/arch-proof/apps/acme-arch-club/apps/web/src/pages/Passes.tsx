import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ApiProblem, api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { PASS_WORDS, euros, onDay } from "../lib/words";

interface Pass {
  id: string;
  kind: string;
  amount_cents: number;
  state: "open" | "active";
  valid_until: string;
}

export function Passes() {
  const [search] = useSearchParams();
  const back = { pass: search.get("pass"), session: search.get("session") };
  const [hint, setHint] = useState<string | null>(null);
  const passes = useApi<{ passes: Pass[] }>("/me/passes");
  const prices = useApi<{ prices: { kind: string; cents: number; days: number }[] }>("/passes/prices");
  const { reload } = passes;

  // Back from the payment page, with the number of its session in the address.
  useEffect(() => {
    if (!back.pass || !back.session) return;
    api
      .post(`/passes/${encodeURIComponent(back.pass)}/activate`, { session: back.session })
      .then(reload)
      .catch((err: unknown) => {
        setHint(err instanceof ApiProblem ? err.message : "The server can't be reached.");
      });
  }, [back.pass, back.session, reload]);

  const pay = useAction(async (id: string) => {
    const { url } = await api.post<{ url: string }>(`/passes/${id}/payment`);
    window.location.assign(url);
  });
  const buy = useAction(async (kind: string) => {
    const { id } = await api.post<{ id: string }>("/passes", { kind });
    await pay.run(id);
  });

  return (
    <>
      <h1>Passes</h1>
      <Problem text={passes.problem ?? hint ?? buy.problem ?? pay.problem} />
      <ul className="cards">
        {passes.data?.passes.map((pass) => (
          <li key={pass.id} className="card">
            <h2>{PASS_WORDS[pass.kind] ?? pass.kind}</h2>
            <p>{pass.state === "active" ? `Until ${onDay(pass.valid_until)}` : "Not paid yet"}</p>
            {pass.state === "open" && (
              <button type="button" onClick={() => void pay.run(pass.id)} disabled={pay.running}>
                Pay {euros(pass.amount_cents)}
              </button>
            )}
          </li>
        ))}
      </ul>
      <h2>Buy a pass</h2>
      <Problem text={prices.problem} />
      <ul className="cards">
        {prices.data?.prices.map((price) => (
          <li key={price.kind} className="card">
            <h3>{PASS_WORDS[price.kind] ?? price.kind}</h3>
            <p>
              {euros(price.cents)}, good for {price.days} days
            </p>
            <button type="button" onClick={() => void buy.run(price.kind)} disabled={buy.running}>
              Buy
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
