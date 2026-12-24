import { useState, type FormEvent } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";

/** Asks for a mail with a link to a new password. */
export function Forgot() {
  const [email, setEmail] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const ask = useAction(async () => {
    const answer = await api.post<{ message: string }>("/auth/forgot", { email });
    setMessage(answer.message);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void ask.run();
  }

  return (
    <main>
      <h1>A new password</h1>
      {message ? (
        <p role="status">{message}</p>
      ) : (
        <form onSubmit={submit}>
          <label>
            Your email address
            <input type="email" required value={email} onChange={(event) => setEmail(event.target.value)} />
          </label>
          <Problem text={ask.problem} />
          <button type="submit" disabled={ask.running}>
            Send me a link
          </button>
        </form>
      )}
      <Link to="/login">Back</Link>
    </main>
  );
}

/** The page behind the link in that mail. */
export function Reset() {
  const navigate = useNavigate();
  const [search] = useSearchParams();
  const token = search.get("token") ?? "";
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const save = useAction(async () => {
    await api.post("/auth/reset", { token, password });
    navigate("/");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <main>
      <h1>Choose a new password</h1>
      <form onSubmit={submit}>
        <label>
          New password, ten characters or more
          <input
            type="password"
            autoComplete="new-password"
            minLength={10}
            required
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <label>
          Once more
          <input type="password" required value={again} onChange={(event) => setAgain(event.target.value)} />
        </label>
        {again !== "" && again !== password && <Problem text="The two passwords are different." />}
        <Problem text={save.problem} />
        <button type="submit" disabled={save.running || token === "" || again !== password}>
          Save
        </button>
      </form>
    </main>
  );
}
