import { useState, type FormEvent } from "react";
import { api } from "../../api/client";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { atTime, euros } from "../../lib/words";

/** The page that stays open on the computer at the entrance. */
export function Desk() {
  return (
    <>
      <h1>Front desk</h1>
      <CheckIn />
      <Lockers />
      <Sales />
      <FoundThings />
      <ShiftBook />
    </>
  );
}

interface Visitor {
  id: string;
  name: string;
  courses: { id: string; title: string; starts_at: string }[];
}

function CheckIn() {
  const [card, setCard] = useState("");
  const [visitor, setVisitor] = useState<Visitor | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const scan = useAction(async () => {
    setMessage(null);
    setVisitor(await api.post<Visitor>("/checkin/card", { card: card.trim() }));
    setCard("");
  });
  const arrive = useAction(async (person: Visitor, courseId: string) => {
    setMessage(null);
    const answer = await api.post<{ first: boolean }>("/checkin/arrived", { courseId, memberId: person.id });
    setMessage(answer.first ? `${person.name} is in.` : `${person.name} was here before.`);
    setVisitor(null);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void scan.run();
  }

  return (
    <section>
      <h2>Arrivals</h2>
      <form onSubmit={submit}>
        <label>
          Hold the card to the reader
          <input required autoComplete="off" value={card} onChange={(event) => setCard(event.target.value)} />
        </label>
      </form>
      <Problem text={scan.problem ?? arrive.problem} />
      {message && <p role="status">{message}</p>}
      {visitor && (
        <div className="card">
          <h3>{visitor.name}</h3>
          {visitor.courses.length === 0 && <p>No paid course today.</p>}
          {visitor.courses.map((course) => (
            <button key={course.id} type="button" onClick={() => void arrive.run(visitor, course.id)}>
              {course.title}, {atTime(course.starts_at)}
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

function Lockers() {
  const { data, problem, reload } = useApi<{
    free: number[];
    loans: { id: string; locker: number; member: string; lent_by: string; lent_at: string }[];
  }>("/desk/lockers");
  const [member, setMember] = useState("");
  const [locker, setLocker] = useState("");
  const lend = useAction(async () => {
    await api.post("/desk/lockers", { member: member.trim(), locker: Number(locker) });
    setMember("");
    setLocker("");
    reload();
  });
  const back = useAction(async (id: string) => {
    await api.post(`/desk/lockers/${id}/back`);
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void lend.run();
  }

  return (
    <section>
      <h2>Lockers</h2>
      <Problem text={problem ?? lend.problem ?? back.problem} />
      <form onSubmit={submit}>
        <label>
          Member number
          <input required value={member} onChange={(event) => setMember(event.target.value)} />
        </label>
        <label>
          Locker
          <select required value={locker} onChange={(event) => setLocker(event.target.value)}>
            <option value="">Choose one</option>
            {data?.free.map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <button type="submit" disabled={lend.running}>
          Hand out the key
        </button>
      </form>
      <ul>
        {data?.loans.map((loan) => (
          <li key={loan.id}>
            {loan.locker}: {loan.member}, {atTime(loan.lent_at)}, from {loan.lent_by}{" "}
            <button type="button" className="plain" onClick={() => void back.run(loan.id)}>
              Key is back
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Sales() {
  const articles = useApi<{ articles: { article: string; cents: number }[] }>("/desk/articles");
  const today = useApi<{ sales: { sold_by: string; cents: number; sales: number }[] }>("/desk/sales/today");
  const [member, setMember] = useState("");
  const sell = useAction(async (article: string) => {
    await api.post("/desk/sales", { member: member.trim(), article });
    today.reload();
  });
  return (
    <section>
      <h2>Sales</h2>
      <label>
        Member number
        <input value={member} onChange={(event) => setMember(event.target.value)} />
      </label>
      <Problem text={articles.problem ?? today.problem ?? sell.problem} />
      {articles.data?.articles.map((sale) => (
        <button
          key={sale.article}
          type="button"
          disabled={sell.running || member.trim() === ""}
          onClick={() => void sell.run(sale.article)}
        >
          {sale.article}, {euros(sale.cents)}
        </button>
      ))}
      <ul>
        {today.data?.sales.map((line) => (
          <li key={line.sold_by}>
            {line.sold_by}: {line.sales} sales, {euros(line.cents)}
          </li>
        ))}
      </ul>
    </section>
  );
}

function FoundThings() {
  const { data, problem, reload } = useApi<{ things: { id: string; what: string; found_where: string }[] }>(
    "/desk/found",
  );
  const [what, setWhat] = useState("");
  const [where, setWhere] = useState("");
  const keep = useAction(async () => {
    await api.post("/desk/found", { what, where });
    setWhat("");
    setWhere("");
    reload();
  });
  const giveBack = useAction(async (id: string) => {
    const member = window.prompt("The number on the owner's card");
    if (!member) return;
    await api.post(`/desk/found/${id}/owner`, { member: member.trim(), here: true });
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void keep.run();
  }

  return (
    <section>
      <h2>Left behind</h2>
      <Problem text={problem ?? keep.problem ?? giveBack.problem} />
      <form onSubmit={submit}>
        <label>
          What is it?
          <input required maxLength={300} value={what} onChange={(event) => setWhat(event.target.value)} />
        </label>
        <label>
          Where was it?
          <input required maxLength={300} value={where} onChange={(event) => setWhere(event.target.value)} />
        </label>
        <button type="submit" disabled={keep.running}>
          Keep it
        </button>
      </form>
      <ul>
        {data?.things.map((thing) => (
          <li key={thing.id}>
            {thing.what}, {thing.found_where}{" "}
            <button type="button" className="plain" onClick={() => void giveBack.run(thing.id)}>
              The owner is here
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function ShiftBook() {
  const { data, problem, reload } = useApi<{
    notes: { id: string; body: string; written_by: string; created_at: string }[];
  }>("/desk/notes");
  const [body, setBody] = useState("");
  const write = useAction(async () => {
    await api.post("/desk/notes", { body });
    setBody("");
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void write.run();
  }

  return (
    <section>
      <h2>For the next shift</h2>
      <Problem text={problem ?? write.problem} />
      <form onSubmit={submit}>
        <label>
          Note
          <textarea required maxLength={300} value={body} onChange={(event) => setBody(event.target.value)} />
        </label>
        <button type="submit" disabled={write.running}>
          Write it down
        </button>
      </form>
      <ul>
        {data?.notes.map((note) => (
          <li key={note.id}>
            {note.body}
            <span className="soft">
              {" "}
              {note.written_by}, {atTime(note.created_at)}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
