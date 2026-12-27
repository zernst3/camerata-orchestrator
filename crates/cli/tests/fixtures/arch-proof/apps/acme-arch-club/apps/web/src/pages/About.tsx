import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useMe } from "../lib/me";
import { useAction } from "../lib/useAction";
import { useSetting } from "../lib/useSetting";
import { euros } from "../lib/words";

/** The page "About me": name, phone, birthday, the newsletter and the password. */
export function About() {
  const { me, reload } = useMe();
  const [name, setName] = useState(me.name);
  const [phone, setPhone] = useState(me.phone ?? "");
  const [birthday, setBirthday] = useState(me.birthday?.slice(0, 10) ?? "");
  const [saved, setSaved] = useState(false);
  const newsletter = useSetting("newsletter", me.newsletter);

  const save = useAction(async () => {
    setSaved(false);
    await api.patch("/me", { name, phone: phone.trim() || null, birthday: birthday || null });
    setSaved(true);
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <>
      <h1>About me</h1>
      <p>Your credit: {euros(me.credit_cents)}</p>
      <form onSubmit={submit} onChange={() => setSaved(false)}>
        <label>
          Name
          <input required maxLength={120} value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        <label>
          Phone
          <input type="tel" maxLength={30} value={phone} onChange={(event) => setPhone(event.target.value)} />
        </label>
        <label>
          Birthday
          <input type="date" value={birthday} onChange={(event) => setBirthday(event.target.value)} />
        </label>
        {saved && <p role="status">Your changes were saved.</p>}
        <Problem text={save.problem} />
        <button type="submit" disabled={save.running}>
          Save
        </button>
      </form>

      <h2>News from the club</h2>
      <label>
        <input
          type="checkbox"
          checked={newsletter.value}
          disabled={newsletter.change.running}
          onChange={(event) => void newsletter.change.run(event.target.checked)}
        />
        Send me the newsletter
      </label>
      {newsletter.message && <p role="status">{newsletter.message}</p>}
      <Problem text={newsletter.change.problem} />

      <PasswordForm />
    </>
  );
}

function PasswordForm() {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [done, setDone] = useState(false);
  const change = useAction(async () => {
    setDone(false);
    await api.put("/auth/password", { current, next });
    setCurrent("");
    setNext("");
    setDone(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void change.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>My password</h2>
      <label>
        The one you use now
        <input
          type="password"
          autoComplete="current-password"
          required
          value={current}
          onChange={(event) => setCurrent(event.target.value)}
        />
      </label>
      <label>
        The new one, ten characters or more
        <input
          type="password"
          autoComplete="new-password"
          required
          minLength={10}
          value={next}
          onChange={(event) => setNext(event.target.value)}
        />
      </label>
      {done && <p role="status">Your password was changed. You are signed out on your other devices.</p>}
      <Problem text={change.problem} />
      <button type="submit" disabled={change.running}>
        Change it
      </button>
    </form>
  );
}
