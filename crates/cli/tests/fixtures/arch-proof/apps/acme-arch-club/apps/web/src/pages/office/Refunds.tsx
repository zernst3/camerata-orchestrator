import { BALANCE_PATH, REFUNDS_PATH, payBack, type Refund } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { euros } from "../../lib/words";

export function Refunds() {
  const { data, problem, reload } = useApi<{ refunds: Refund[] }>(REFUNDS_PATH);
  const balance = useApi<{ balance: { amount: number } | null }>(BALANCE_PATH);
  const pay = useAction(async (refund: Refund) => {
    if (!window.confirm(`Pay ${euros(refund.amount_cents)} back to ${refund.name}?`)) return;
    await payBack(refund.id);
    reload();
  });
  return (
    <>
      <h1>Refunds</h1>
      <p>Money at Paylane: {balance.data?.balance ? euros(balance.data.balance.amount) : "-"}</p>
      <Problem text={problem ?? pay.problem} />
      <table>
        <tbody>
          {data?.refunds.map((refund) => (
            <tr key={refund.id}>
              <td>{refund.name}</td>
              <td>{refund.title}</td>
              <td>{euros(refund.amount_cents)}</td>
              <td>
                <button type="button" disabled={pay.running} onClick={() => void pay.run(refund)}>
                  Pay back
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
