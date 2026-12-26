/** The way into the box office: email and password, and a code from the phone for who has set it up. */
import { createClient } from "@supabase/supabase-js";
import { type FormEvent, useEffect, useState } from "react";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export function SignIn({ onDone }: { onDone: (next: "/" | "/code") => void }) {
  const [problem, setProblem] = useState("");

  async function enter(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const { error } = await supabase.auth.signInWithPassword({
      email: String(form.get("email")),
      password: String(form.get("password")),
    });
    if (error) {
      setProblem("Email address or password is wrong.");
      return;
    }
    const { data, error: unread } = await supabase.auth.mfa.getAuthenticatorAssuranceLevel();
    if (unread) {
      setProblem("That did not work. Please try again.");
      return;
    }
    onDone(data.nextLevel === "aal2" ? "/code" : "/");
  }

  return (
    <form onSubmit={enter}>
      <input name="email" type="email" autoComplete="email" aria-label="Email" required />
      <input name="password" type="password" aria-label="Password" required />
      <button>Sign in</button>
      <p role="alert">{problem}</p>
    </form>
  );
}

/** The page "/code" after the password. */
export function PhoneCode({ onDone }: { onDone: () => void }) {
  const [problem, setProblem] = useState("");

  async function check(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const code = String(new FormData(event.currentTarget).get("code"));
    const { data: factors, error: unread } = await supabase.auth.mfa.listFactors();
    if (unread) {
      setProblem("That did not work. Please try again.");
      return;
    }
    const phone = factors.totp[0];
    if (!phone) {
      setProblem("Please set up your phone first, on the page Your account.");
      return;
    }
    const { error } = await supabase.auth.mfa.challengeAndVerify({ factorId: phone.id, code });
    if (error) setProblem("This code is not right. Please wait for the next one.");
    else onDone();
  }

  return (
    <form onSubmit={check}>
      <input
        name="code"
        inputMode="numeric"
        autoComplete="one-time-code"
        pattern="[0-9]{6}"
        aria-label="Code from your phone"
        required
      />
      <button>Go on</button>
      <p role="alert">{problem}</p>
    </form>
  );
}

type Setup = { factorId: string; picture: string; secret: string };

/** On the page "Your account": connects an authenticator app with this login. */
export function PhoneSetup() {
  const [setup, setSetup] = useState<Setup | null>(null);
  const [state, setState] = useState<"unknown" | "off" | "on">("unknown");
  const [problem, setProblem] = useState("");

  useEffect(() => {
    let shown = true;
    supabase.auth.mfa.listFactors().then(({ data, error }) => {
      if (!shown) return;
      if (error) setProblem("This can't be shown right now. Please load the page again.");
      else setState(data.totp.length > 0 ? "on" : "off");
    });
    return () => {
      shown = false;
    };
  }, []);

  async function start() {
    setProblem("");
    const { data, error } = await supabase.auth.mfa.enroll({
      factorType: "totp",
      friendlyName: `Phone, ${new Date().toISOString().slice(0, 16)}`,
    });
    if (error) setProblem("That did not work. Please try again.");
    else setSetup({ factorId: data.id, picture: data.totp.qr_code, secret: data.totp.secret });
  }

  async function finish(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!setup) return;
    const code = String(new FormData(event.currentTarget).get("code"));
    const { error } = await supabase.auth.mfa.challengeAndVerify({
      factorId: setup.factorId,
      code,
    });
    if (error) {
      setProblem("This code is not right. Please wait for the next one.");
      return;
    }
    setSetup(null);
    setState("on");
  }

  if (state === "on") return <p>Your phone is connected with this login.</p>;
  if (!setup) {
    return (
      <section>
        <button onClick={start} disabled={state === "unknown"}>
          Connect your phone
        </button>
        <p role="alert">{problem}</p>
      </section>
    );
  }
  return (
    <form onSubmit={finish}>
      <img src={setup.picture} alt="Code to scan with your authenticator app" />
      <p>Or type it in: {setup.secret}</p>
      <input name="code" inputMode="numeric" pattern="[0-9]{6}" aria-label="Code" required />
      <button>Connect</button>
      <p role="alert">{problem}</p>
    </form>
  );
}
