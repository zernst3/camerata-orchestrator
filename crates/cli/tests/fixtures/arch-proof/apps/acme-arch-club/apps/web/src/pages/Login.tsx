import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";

export function Login() {
  const navigate = useNavigate();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const login = useAction(async () => {
    await api.post("/auth/login", { email, password });
    navigate("/");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void login.run();
  }

  return (
    <main>
      <h1>Sign in</h1>
      <form onSubmit={submit}>
        <label>
          Email address
          <input
            type="email"
            autoComplete="email"
            required
            value={email}
            onChange={(event) => setEmail(event.target.value)}
          />
        </label>
        <label>
          Password
          <input
            type="password"
            autoComplete="current-password"
            required
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <Problem text={login.problem} />
        <button type="submit" disabled={login.running}>
          Sign in
        </button>
      </form>
      <p>
        <Link to="/forgot">I have forgotten my password</Link>
      </p>
      <p>
        New here? <Link to="/join">Join the club</Link>
      </p>
    </main>
  );
}
