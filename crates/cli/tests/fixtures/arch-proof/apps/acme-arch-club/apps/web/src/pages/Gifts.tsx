import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useMe } from "../lib/me";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { euros } from "../lib/words";

interface Card {
  id: string;
  code: string;
  receiver_email: string;
  amount_cents: number;
  paid: boolean;
}

export function Gifts() {
  const { me, reload } = useMe();
  const { data, problem } = useApi<{ cards: Card[] }>("/gifts");
  return (
    <>
      <h1>Gifts</h1>
      <p>Your credit: {euros(me.credit_cents)}</p>
      <VoucherForm onDone={reload} />
      <GiftForm />
      <CreditForm onDone={reload} />
      <h2>Cards that you have bought</h2>
      <Problem text={problem} />
      <ul>
        {data?.cards.map((card) => (
          <li key={card.id}>
            {euros(card.amount_cents)} for {card.receiver_email}, {card.paid ? `code ${card.code}` : "not paid yet"}
          </li>
        ))}
      </ul>
    </>
  );
}

function VoucherForm({ onDone }: { onDone: () => void }) {
  const [code, setCode] = useState("");
  const [worth, setWorth] = useState<number | null>(null);
  const use = useAction(async () => {
    const answer = await api.post<{ cents: number }>("/payments/vouchers", { code });
    setWorth(answer.cents);
    setCode("");
    onDone();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void use.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>I have a code</h2>
      <label>
        Code
        <input required maxLength={16} value={code} onChange={(event) => setCode(event.target.value)} />
      </label>
      {worth !== null && <p role="status">{euros(worth)} were added to your credit.</p>}
      <Problem text={use.problem} />
      <button type="submit" disabled={use.running}>
        Use it
      </button>
    </form>
  );
}

function GiftForm() {
  const [receiver, setReceiver] = useState("");
  const [amount, setAmount] = useState("25");
  const buy = useAction(async () => {
    const { url } = await api.post<{ url: string }>("/gifts", { receiver, cents: Number(amount) * 100 });
    window.location.assign(url);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void buy.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Buy a gift card</h2>
      <label>
        For, as an email address
        <input type="email" required value={receiver} onChange={(event) => setReceiver(event.target.value)} />
      </label>
      <label>
        Worth
        <select value={amount} onChange={(event) => setAmount(event.target.value)}>
          {["10", "25", "50", "100"].map((euro) => (
            <option key={euro} value={euro}>
              {euro} euros
            </option>
          ))}
        </select>
      </label>
      <Problem text={buy.problem} />
      <button type="submit" disabled={buy.running}>
        Buy
      </button>
    </form>
  );
}

function CreditForm({ onDone }: { onDone: () => void }) {
  const [to, setTo] = useState("");
  const [amount, setAmount] = useState("5");
  const [done, setDone] = useState(false);
  const give = useAction(async () => {
    setDone(false);
    await api.post("/gifts/credit", { to: to.trim(), cents: Math.round(Number(amount) * 100) });
    setDone(true);
    onDone();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void give.run();
  }

  return (
    <form onSubmit={submit} onChange={() => setDone(false)}>
      <h2>Give some of my credit</h2>
      <label>
        Member number, as it stands on the card
        <input required value={to} onChange={(event) => setTo(event.target.value)} />
      </label>
      <label>
        Euros
        <input
          type="number"
          min={1}
          max={200}
          step="0.01"
          required
          value={amount}
          onChange={(event) => setAmount(event.target.value)}
        />
      </label>
      {done && <p role="status">Your gift has arrived.</p>}
      <Problem text={give.problem} />
      <button type="submit" disabled={give.running}>
        Give it
      </button>
    </form>
  );
}
