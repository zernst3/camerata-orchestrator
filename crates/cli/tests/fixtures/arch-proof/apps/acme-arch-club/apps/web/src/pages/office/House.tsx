import { useState, type FormEvent } from "react";
import {
  CLOSING_DAYS_PATH,
  COURTS_PATH,
  addCourt,
  closeOn,
  printList,
  saveCourt,
  sendNotice,
  sendStormMessage,
  type ClosingDay,
  type Court,
} from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { onDay } from "../../lib/words";

const HOURS = Array.from({ length: 17 }, (_, n) => `${String(n + 6).padStart(2, "0")}:00`);

/** Courts, closing days and the messages that go out from the hall. */
export function House() {
  const courts = useApi<{ courts: Court[] }>(COURTS_PATH);
  return (
    <>
      <h1>House</h1>
      <Problem text={courts.problem} />
      {courts.data && <Courts key={courts.data.courts.length} loaded={courts.data.courts} onSaved={courts.reload} />}
      <NewCourt onAdded={courts.reload} />
      <ClosingDays />
      <Notice />
      <Storm />
      <DoorSign />
      <PrintForm />
    </>
  );
}

// ── Courts ──────────────────────────────────────────────────────────────────

/** The opening times of all courts in one table. Nothing is stored before "Save" is pressed. */
function Courts({ loaded, onSaved }: { loaded: Court[]; onSaved: () => void }) {
  const [courts, setCourts] = useState(loaded);
  const [changed, setChanged] = useState<string[]>([]);

  function change(id: string, part: Partial<Court>) {
    const court = courts.find((entry) => entry.id === id);
    if (court) Object.assign(court, part);
    setCourts([...courts]);
    setChanged((old) => (old.includes(id) ? old : [...old, id]));
  }

  function undo() {
    setCourts(loaded);
    setChanged([]);
  }

  const save = useAction(async () => {
    for (const court of courts.filter((entry) => changed.includes(entry.id))) {
      await saveCourt({ ...court, opens_at: court.opens_at.slice(0, 5), closes_at: court.closes_at.slice(0, 5) });
    }
    setChanged([]);
    onSaved();
  });

  return (
    <section>
      <h2>Courts</h2>
      <table>
        <thead>
          <tr>
            <th>Name</th>
            <th>Opens</th>
            <th>Closes</th>
          </tr>
        </thead>
        <tbody>
          {courts.map((court) => (
            <tr key={court.id}>
              <td>
                <input
                  aria-label="Name"
                  maxLength={60}
                  value={court.name}
                  onChange={(event) => change(court.id, { name: event.target.value })}
                />
              </td>
              <td>
                <HourSelect
                  label="Opens"
                  value={court.opens_at}
                  onChange={(hour) => change(court.id, { opens_at: hour })}
                />
              </td>
              <td>
                <HourSelect
                  label="Closes"
                  value={court.closes_at}
                  onChange={(hour) => change(court.id, { closes_at: hour })}
                />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <Problem text={save.problem} />
      <button type="button" onClick={save.run} disabled={save.running || changed.length === 0}>
        Save
      </button>
      <button type="button" className="plain" onClick={undo} disabled={changed.length === 0}>
        Undo my changes
      </button>
    </section>
  );
}

function HourSelect({ label, value, onChange }: { label: string; value: string; onChange: (hour: string) => void }) {
  return (
    <select aria-label={label} value={value.slice(0, 5)} onChange={(event) => onChange(event.target.value)}>
      {HOURS.map((hour) => (
        <option key={hour}>{hour}</option>
      ))}
    </select>
  );
}

function NewCourt({ onAdded }: { onAdded: () => void }) {
  const [name, setName] = useState("");
  const add = useAction(async () => {
    await addCourt({ name, opens_at: "08:00", closes_at: "22:00" });
    setName("");
    onAdded();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        A new court
        <input required maxLength={60} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <Problem text={add.problem} />
      <button type="submit" disabled={add.running}>
        Add
      </button>
    </form>
  );
}

// ── Closing days ────────────────────────────────────────────────────────────

function ClosingDays() {
  const { data, problem, reload } = useApi<{ days: ClosingDay[] }>(CLOSING_DAYS_PATH);
  const [day, setDay] = useState("");
  const [reason, setReason] = useState("");
  const add = useAction(async () => {
    await closeOn({ day, reason });
    setDay("");
    setReason("");
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <section>
      <h2>Closing days</h2>
      <Problem text={problem ?? add.problem} />
      <ul>
        {data?.days.map((entry) => (
          <li key={entry.day}>
            {onDay(entry.day)}: {entry.reason}
          </li>
        ))}
      </ul>
      <form onSubmit={submit}>
        <label>
          Day
          <input type="date" required value={day} onChange={(event) => setDay(event.target.value)} />
        </label>
        <label>
          Reason
          <input required maxLength={120} value={reason} onChange={(event) => setReason(event.target.value)} />
        </label>
        <button type="submit" disabled={add.running}>
          Close the club on this day
        </button>
      </form>
    </section>
  );
}

// ── Messages ────────────────────────────────────────────────────────────────

/** A line above the live scores, for everybody who watches them. */
function Notice() {
  const [text, setText] = useState("");
  const send = useAction(async () => {
    await sendNotice(text);
    setText("");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void send.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Above the live scores</h2>
      <label>
        Line
        <input required maxLength={200} value={text} onChange={(event) => setText(event.target.value)} />
      </label>
      <Problem text={send.problem} />
      <button type="submit" disabled={send.running}>
        Show it
      </button>
    </form>
  );
}

/** A text to everybody, for days on which the club has to close at once. */
function Storm() {
  const [body, setBody] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const send = useAction(async () => {
    if (!window.confirm("Send this text to all members now?")) return;
    setMessage(null);
    const { people, failed } = await sendStormMessage(body);
    setMessage(failed === 0 ? `${people} people were told.` : `${failed} of ${people} texts were not sent.`);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void send.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Tell everybody at once</h2>
      <label>
        Text message
        <textarea required maxLength={300} value={body} onChange={(event) => setBody(event.target.value)} />
      </label>
      {message && <p role="status">{message}</p>}
      <Problem text={send.problem} />
      <button type="submit" disabled={send.running}>
        Send to all members
      </button>
    </form>
  );
}

// ── The signs at the doors ──────────────────────────────────────────────────

const CODE_WRITER: string = "https://esm.sh/qrcode";

/** A code for the door of a court. Members scan it and see on their phone what is free. */
function DoorSign() {
  const [picture, setPicture] = useState<string | null>(null);
  const draw = useAction(async () => {
    const { toDataURL } = await import(/* @vite-ignore */ CODE_WRITER);
    setPicture(await toDataURL(`${window.location.origin}/courts`, { width: 480 }));
  });

  return (
    <section>
      <h2>A sign for the doors</h2>
      {picture && <img src={picture} width={240} height={240} alt="Code that opens the page Courts" />}
      <Problem text={draw.problem} />
      <button type="button" onClick={draw.run} disabled={draw.running}>
        Draw it
      </button>
    </section>
  );
}

// ── The printer in the hall ─────────────────────────────────────────────────

function PrintForm() {
  const [name, setName] = useState("");
  const [body, setBody] = useState("");
  const [done, setDone] = useState(false);
  const print = useAction(async () => {
    setDone(false);
    await printList(name, body);
    setBody("");
    setDone(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void print.run();
  }

  return (
    <form onSubmit={submit} onChange={() => setDone(false)}>
      <h2>Print a list in the hall</h2>
      <label>
        Heading
        <input required maxLength={100} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        Lines
        <textarea required maxLength={20_000} value={body} onChange={(event) => setBody(event.target.value)} />
      </label>
      {done && <p role="status">The printer has it.</p>}
      <Problem text={print.problem} />
      <button type="submit" disabled={print.running}>
        Print
      </button>
    </form>
  );
}
