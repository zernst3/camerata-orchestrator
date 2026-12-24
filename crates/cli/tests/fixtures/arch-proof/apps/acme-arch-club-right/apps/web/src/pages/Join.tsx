import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";

interface Form {
  first: string;
  last: string;
  email: string;
  phone: string;
  password: string;
  again: string;
  role: "member" | "coach";
  rules: boolean;
}

const EMPTY: Form = {
  first: "",
  last: "",
  email: "",
  phone: "",
  password: "",
  again: "",
  role: "member",
  rules: false,
};

const STEPS = ["About you", "How we reach you", "Your password", "Look it over"] as const;

/** What is missing on a step, or null when a person may go on. */
function missing(step: number, form: Form): string | null {
  if (step === 0) {
    if (!form.first.trim() || !form.last.trim()) return "Please tell us your first and last name.";
  }
  if (step === 1) {
    if (!/^\S+@\S+\.\S+$/.test(form.email.trim())) return "Please check your email address.";
    if (form.phone.trim() && !/^[+\d][\d\s/-]{5,28}$/.test(form.phone.trim())) {
      return "Please check your phone number.";
    }
  }
  if (step === 2) {
    if (form.password.length < 10) return "Please use ten characters or more.";
    if (form.password !== form.again) return "The two passwords are different.";
  }
  if (step === 3 && !form.rules) return "Please read the rules of the house first.";
  return null;
}

/** The dots at the top that show how far a person is. */
function Progress({ step }: { step: number }) {
  return (
    <ol aria-label="Steps">
      {STEPS.map((name, n) => (
        <li key={name} aria-current={n === step ? "step" : undefined} className={n > step ? "soft" : undefined}>
          {name}
        </li>
      ))}
    </ol>
  );
}

/** One line of the last step. */
function Line({ label, value }: { label: string; value: string }) {
  return (
    <tr>
      <th scope="row">{label}</th>
      <td>{value || <span className="soft">not given</span>}</td>
    </tr>
  );
}

export function Join() {
  const [step, setStep] = useState(0);
  const [form, setForm] = useState<Form>(EMPTY);
  const [hint, setHint] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const join = useAction(async () => {
    const answer = await api.post<{ message: string }>("/auth/join", {
      name: `${form.first.trim()} ${form.last.trim()}`,
      email: form.email.trim(),
      phone: form.phone.trim() || undefined,
      password: form.password,
      role: form.role,
    });
    setMessage(answer.message);
  });

  function change<K extends keyof Form>(name: K, value: Form[K]) {
    setForm((old) => ({ ...old, [name]: value }));
    setHint(null);
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    const problem = missing(step, form);
    if (problem) {
      setHint(problem);
      return;
    }
    if (step < STEPS.length - 1) setStep(step + 1);
    else void join.run();
  }

  if (message) {
    return (
      <main>
        <h1>Welcome</h1>
        <p role="status">{message}</p>
        <Link to="/login">To the sign-in page</Link>
      </main>
    );
  }

  return (
    <main>
      <h1>Join the club</h1>
      <Progress step={step} />
      <form onSubmit={submit} noValidate>
        {step === 0 && (
          <>
            <label>
              First name
              <input
                autoComplete="given-name"
                value={form.first}
                onChange={(event) => change("first", event.target.value)}
              />
            </label>
            <label>
              Last name
              <input
                autoComplete="family-name"
                value={form.last}
                onChange={(event) => change("last", event.target.value)}
              />
            </label>
            <fieldset>
              <legend>What brings you here?</legend>
              <label>
                <input
                  type="radio"
                  name="role"
                  checked={form.role === "member"}
                  onChange={() => change("role", "member")}
                />
                I want to play
              </label>
              <label>
                <input
                  type="radio"
                  name="role"
                  checked={form.role === "coach"}
                  onChange={() => change("role", "coach")}
                />
                I want to teach
              </label>
            </fieldset>
          </>
        )}

        {step === 1 && (
          <>
            <label>
              Email address
              <input
                type="email"
                autoComplete="email"
                value={form.email}
                onChange={(event) => change("email", event.target.value)}
              />
            </label>
            <label>
              Phone
              <input
                type="tel"
                autoComplete="tel"
                value={form.phone}
                onChange={(event) => change("phone", event.target.value)}
              />
            </label>
            <p className="soft">We send you a text on the day before a course and when the club has to close.</p>
          </>
        )}

        {step === 2 && (
          <>
            <label>
              Password, ten characters or more
              <input
                type="password"
                autoComplete="new-password"
                value={form.password}
                onChange={(event) => change("password", event.target.value)}
              />
            </label>
            <label>
              Once more
              <input
                type="password"
                autoComplete="new-password"
                value={form.again}
                onChange={(event) => change("again", event.target.value)}
              />
            </label>
          </>
        )}

        {step === 3 && (
          <>
            <table>
              <tbody>
                <Line label="Name" value={`${form.first} ${form.last}`} />
                <Line label="Email" value={form.email} />
                <Line label="Phone" value={form.phone} />
                <Line label="You want to" value={form.role === "coach" ? "teach" : "play"} />
              </tbody>
            </table>
            <details>
              <summary>The rules of the house</summary>
              <ul>
                <li>Wear shoes with light soles in the hall.</li>
                <li>Leave the court five minutes before your hour is over.</li>
                <li>Give a seat back when you can't come, so that somebody else can have it.</li>
                <li>Lockers are emptied every evening.</li>
              </ul>
            </details>
            <label>
              <input
                type="checkbox"
                checked={form.rules}
                onChange={(event) => change("rules", event.target.checked)}
              />
              I have read the rules of the house
            </label>
          </>
        )}

        <Problem text={hint ?? join.problem} />
        <div>
          {step > 0 && (
            <button type="button" className="plain" onClick={() => setStep(step - 1)}>
              Back
            </button>
          )}
          <button type="submit" disabled={join.running}>
            {step < STEPS.length - 1 ? "Next" : "Join"}
          </button>
        </div>
      </form>
      <p>
        You have an account? <Link to="/login">Sign in</Link>
      </p>
    </main>
  );
}
