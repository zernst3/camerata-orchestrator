import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { takeAway } from "../lib/takeAway";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";

interface Partner {
  id: string;
  name: string;
  target_url: string;
  failed: number;
}

/** Programs of the member's own that hear about every change of a booking. */
export function Partners() {
  const { data, problem, reload } = useApi<{ partners: Partner[] }>("/me/partners");
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const add = useAction(async () => {
    await api.post("/me/partners", { name, target_url: address });
    setName("");
    setAddress("");
    reload();
  });
  const remove = useAction(async (partner: Partner) => {
    if (await takeAway(`/me/partners/${partner.id}`, partner.name)) reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <>
      <h1>My programs</h1>
      <p>We send a short JSON text to the address when one of your bookings changes.</p>
      <Problem text={problem ?? remove.problem} />
      <ul>
        {data?.partners.map((partner) => (
          <li key={partner.id}>
            {partner.name} ({new URL(partner.target_url).hostname})
            {partner.failed > 0 && <span className="problem"> {partner.failed} texts did not arrive</span>}{" "}
            <button type="button" className="plain" onClick={() => void remove.run(partner)}>
              Take away
            </button>
          </li>
        ))}
      </ul>
      <form onSubmit={submit}>
        <label>
          Name
          <input required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        <label>
          Address
          <input
            type="url"
            required
            placeholder="https://"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
          />
        </label>
        <Problem text={add.problem} />
        <button type="submit" disabled={add.running}>
          Add
        </button>
      </form>
    </>
  );
}
