import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { euros, onDay } from "../lib/words";

type Part = "payer" | "child";

interface FamilyAccount {
  id: string;
  name: string;
  credit_cents: number;
  part: Part;
  members: { id: string; name: string; part: Part }[];
}

const PART_WORDS: Record<Part, string> = { payer: "pays", child: "child" };

export function Family() {
  const { data, problem, reload } = useApi<{ family: FamilyAccount | null }>("/family");
  if (problem) return <Problem text={problem} />;
  if (!data) return <p className="soft">One moment...</p>;
  return data.family ? (
    <Account family={data.family} onChange={reload} />
  ) : (
    <>
      <h1>My family</h1>
      <p>In a family account the payers share a credit, and the children book with it.</p>
      <Invitations onChange={reload} />
      <StartForm onChange={reload} />
    </>
  );
}

function Invitations({ onChange }: { onChange: () => void }) {
  const { data, problem, reload } = useApi<{ invitations: { id: string; family: string; part: Part }[] }>(
    "/family/invitations",
  );
  const accept = useAction(async (id: string, part: Part) => {
    await api.post(`/family/invitations/${id}/accept`, { part });
    onChange();
  });
  const decline = useAction(async (id: string) => {
    await api.post(`/family/invitations/${id}/decline`);
    reload();
  });
  return (
    <>
      <Problem text={problem ?? accept.problem ?? decline.problem} />
      <ul>
        {data?.invitations.map((invitation) => (
          <li key={invitation.id}>
            {invitation.family} ({PART_WORDS[invitation.part]}){" "}
            <button
              type="button"
              disabled={accept.running}
              onClick={() => void accept.run(invitation.id, invitation.part)}
            >
              Yes, I am in
            </button>
            <button type="button" className="plain" onClick={() => void decline.run(invitation.id)}>
              No
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}

function StartForm({ onChange }: { onChange: () => void }) {
  const [name, setName] = useState("");
  const start = useAction(async () => {
    await api.post("/family", { name });
    onChange();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void start.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        Name of the family
        <input required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <Problem text={start.problem} />
      <button type="submit" disabled={start.running}>
        Start a family account
      </button>
    </form>
  );
}

function Account({ family, onChange }: { family: FamilyAccount; onChange: () => void }) {
  const isPayer = family.part === "payer";
  const grownUp = useAction(async (id: string) => {
    await api.post(`/family/members/${id}/payer`);
    onChange();
  });
  const leave = useAction(async () => {
    await api.remove("/family/members/me");
    onChange();
  });
  return (
    <>
      <h1>{family.name}</h1>
      <p>Shared credit: {euros(family.credit_cents)}</p>
      <ul>
        {family.members.map((member) => (
          <li key={member.id}>
            {member.name}, {PART_WORDS[member.part]}{" "}
            {isPayer && member.part === "child" && (
              <button type="button" className="plain" onClick={() => void grownUp.run(member.id)}>
                May pay too
              </button>
            )}
          </li>
        ))}
      </ul>
      {isPayer && <InviteForm />}
      {isPayer && <CreditForm onChange={onChange} />}
      {isPayer && <Payments key={family.credit_cents} />}
      <Problem text={grownUp.problem ?? leave.problem} />
      <button type="button" className="plain" onClick={leave.run} disabled={leave.running}>
        Leave the family
      </button>
    </>
  );
}

function InviteForm() {
  const [email, setEmail] = useState("");
  const [part, setPart] = useState<Part>("child");
  const [words, setWords] = useState("");
  const [asked, setAsked] = useState<string | null>(null);
  const invite = useAction(async () => {
    setAsked(null);
    await api.post("/family/invitations", { email, part, words });
    setAsked(email);
    setEmail("");
    setWords("");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void invite.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Ask somebody in</h2>
      <label>
        Email address
        <input type="email" required value={email} onChange={(event) => setEmail(event.target.value)} />
      </label>
      <label>
        As
        <select value={part} onChange={(event) => setPart(event.target.value === "payer" ? "payer" : "child")}>
          <option value="child">a child</option>
          <option value="payer">somebody who pays</option>
        </select>
      </label>
      <label>
        A few words from you
        <textarea maxLength={1_000} value={words} onChange={(event) => setWords(event.target.value)} />
      </label>
      {asked && <p role="status">We have written to {asked}.</p>}
      <Problem text={invite.problem} />
      <button type="submit" disabled={invite.running}>
        Ask
      </button>
    </form>
  );
}

function CreditForm({ onChange }: { onChange: () => void }) {
  const [amount, setAmount] = useState("20");
  const add = useAction(async () => {
    await api.post("/family/credit", { cents: Math.round(Number(amount) * 100) });
    onChange();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Move some of my credit here</h2>
      <label>
        Euros
        <input
          type="number"
          min={1}
          max={500}
          step="0.01"
          required
          value={amount}
          onChange={(event) => setAmount(event.target.value)}
        />
      </label>
      <Problem text={add.problem} />
      <button type="submit" disabled={add.running}>
        Move it
      </button>
    </form>
  );
}

interface FamilyPayment {
  id: string;
  name: string;
  amount_cents: number;
  reason: "added" | "course";
  created_at: string;
}

function Payments() {
  const { data, problem } = useApi<{ payments: FamilyPayment[] }>("/family/payments");
  return (
    <>
      <h2>In and out</h2>
      <Problem text={problem} />
      <table>
        <tbody>
          {data?.payments.map((payment) => (
            <tr key={payment.id}>
              <td>{onDay(payment.created_at)}</td>
              <td>{payment.name}</td>
              <td>{payment.reason === "added" ? "credit added" : "course paid"}</td>
              <td>{euros(payment.amount_cents)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
