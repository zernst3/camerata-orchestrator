import { useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { addCredit, memberPath, saveMember, type MemberDetails, type Role } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { euros, onDay } from "../../lib/words";

const ROLES: Record<Role, string> = { member: "Member", coach: "Coach", office: "Office" };

export function MemberPage() {
  const { id = "" } = useParams();
  const { data: member, problem, reload } = useApi<MemberDetails>(memberPath(id));
  if (problem) return <Problem text={problem} />;
  if (!member) return <p className="soft">One moment...</p>;
  return (
    <>
      <h1>{member.name}</h1>
      <p>
        {member.email}
        {member.phone && `, ${member.phone}`}, here since {onDay(member.created_at)}
      </p>
      <p>Credit: {euros(member.credit_cents)}</p>
      <CreditForm member={member} onDone={reload} />
      <DetailsForm key={member.id} member={member} onDone={reload} />
      <p>
        <a href={`/api/papers/letters/welcome/${member.id}`} target="_blank" rel="noreferrer">
          Print the welcome letter
        </a>
      </p>
    </>
  );
}

function CreditForm({ member, onDone }: { member: MemberDetails; onDone: () => void }) {
  const [amount, setAmount] = useState("");
  const add = useAction(async () => {
    await addCredit(member.id, Math.round(Number(amount) * 100));
    setAmount("");
    onDone();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        Paid in cash, in euros
        <input
          type="number"
          min={1}
          max={1_000}
          step="0.01"
          required
          value={amount}
          onChange={(event) => setAmount(event.target.value)}
        />
      </label>
      <Problem text={add.problem} />
      <button type="submit" disabled={add.running}>
        Add to the credit
      </button>
    </form>
  );
}

function DetailsForm({ member, onDone }: { member: MemberDetails; onDone: () => void }) {
  const [name, setName] = useState(member.name);
  const [role, setRole] = useState<Role>(member.role);
  const [note, setNote] = useState(member.office_note);
  const [saved, setSaved] = useState(false);
  const save = useAction(async () => {
    setSaved(false);
    await saveMember(member.id, { name, role, office_note: note });
    setSaved(true);
    onDone();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <form onSubmit={submit} onChange={() => setSaved(false)}>
      <label>
        Name
        <input required maxLength={120} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        Role
        <select value={role} onChange={(event) => setRole(event.target.value as Role)}>
          {Object.entries(ROLES).map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <label>
        Note, only for the office
        <textarea maxLength={4_000} value={note} onChange={(event) => setNote(event.target.value)} />
      </label>
      {saved && <p role="status">Saved.</p>}
      <Problem text={save.problem} />
      <button type="submit" disabled={save.running}>
        Save
      </button>
    </form>
  );
}
