/** The migraine diary of the Stillwater clinic: a patient's own days, and what helps on a bad one. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import {
  createUserWithEmailAndPassword,
  getAuth,
  onAuthStateChanged,
  sendEmailVerification,
  signInWithEmailAndPassword,
  signOut,
  type User,
} from "firebase/auth";
import {
  addDoc,
  collection,
  deleteDoc,
  doc,
  getDocs,
  getFirestore,
  limit,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  where,
} from "firebase/firestore";
import { type FormEvent, useEffect, useState } from "react";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "stillwater-diary.firebaseapp.com",
  projectId: "stillwater-diary",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);
const entries = collection(db, "entries");

type Entry = { id: string; day: string; strength: number; medicine: string; note: string };
type Article = { id: string; title: string; text: string };

/** The day where the patient is, not the day in UTC. */
function today(): string {
  return new Intl.DateTimeFormat("en-CA").format(new Date());
}

/** Bad days of the last thirty entries, the number the doctor asks for first. */
function badDays(list: Entry[]): number {
  return new Set(list.filter((entry) => entry.strength >= 5).map((entry) => entry.day)).size;
}

function Door() {
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  async function enter(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const { submitter } = event.nativeEvent as SubmitEvent;
    const form = new FormData(event.currentTarget, submitter);
    const email = String(form.get("email"));
    const password = String(form.get("password"));
    setBusy(true);
    setProblem("");
    try {
      if (form.get("way") === "new") {
        const { user } = await createUserWithEmailAndPassword(auth, email, password);
        await sendEmailVerification(user);
      } else {
        await signInWithEmailAndPassword(auth, email, password);
      }
    } catch (error) {
      console.error("no way in", error);
      setProblem("That did not work. Please check the address and the password.");
      setBusy(false);
    }
  }

  return (
    <form onSubmit={enter}>
      <h1>Your migraine diary</h1>
      <label>
        Email <input name="email" type="email" autoComplete="email" required />
      </label>
      <label>
        Password <input name="password" type="password" minLength={10} required />
      </label>
      <button name="way" value="old" disabled={busy}>
        Sign in
      </button>
      <button name="way" value="new" disabled={busy}>
        Create an account
      </button>
      <p role="alert">{problem}</p>
    </form>
  );
}

function Articles() {
  const [articles, setArticles] = useState<Article[]>([]);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    let shown = true;
    getDocs(query(collection(db, "articles"), orderBy("title"), limit(20))).then(
      (found) => {
        if (!shown) return;
        setArticles(
          found.docs.map((one) => ({
            id: one.id,
            title: String(one.get("title")),
            text: String(one.get("text")),
          })),
        );
      },
      (error) => {
        console.error("articles not loaded", error);
        if (shown) setProblem("The articles can't be shown at the moment.");
      },
    );
    return () => {
      shown = false;
    };
  }, []);

  return (
    <section>
      <h2>What helps</h2>
      <p role="alert">{problem}</p>
      {articles.map((article) => (
        <details key={article.id}>
          <summary>{article.title}</summary>
          <p>{article.text}</p>
        </details>
      ))}
    </section>
  );
}

function Days({ user }: { user: User }) {
  const [days, setDays] = useState<Entry[]>([]);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const mine = query(
      entries,
      where("patientId", "==", user.uid),
      orderBy("day", "desc"),
      limit(30),
    );
    return onSnapshot(
      mine,
      (found) => setDays(found.docs.map((one) => ({ id: one.id, ...one.data() }) as Entry)),
      (error) => {
        console.error("diary not loaded", error);
        setProblem("Your diary can't be shown at the moment.");
      },
    );
  }, [user.uid]);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const element = event.currentTarget;
    const form = new FormData(element);
    setBusy(true);
    setProblem("");
    try {
      await addDoc(entries, {
        patientId: user.uid,
        day: String(form.get("day")),
        strength: Number(form.get("strength")),
        medicine: String(form.get("medicine")).trim(),
        note: String(form.get("note")).trim(),
        savedAt: serverTimestamp(),
      });
      element.reset();
    } catch (error) {
      console.error("entry not saved", error);
      setProblem("The entry was not saved. Please try again.");
    } finally {
      setBusy(false);
    }
  }

  async function remove(entry: Entry) {
    if (!window.confirm(`Remove the entry of ${entry.day}?`)) return;
    try {
      await deleteDoc(doc(entries, entry.id));
    } catch (error) {
      console.error("entry not removed", error);
      setProblem("The entry is still there. Please try again.");
    }
  }

  return (
    <section>
      <h2>Your days</h2>
      <form onSubmit={save}>
        <input name="day" type="date" defaultValue={today()} max={today()} aria-label="Day" required />
        <input name="strength" type="number" min={0} max={10} aria-label="Pain, 0 to 10" required />
        <input name="medicine" maxLength={80} aria-label="Medicine" />
        <textarea name="note" maxLength={1000} aria-label="Sleep, food, stress" />
        <button disabled={busy}>Save</button>
      </form>
      <p role="alert">{problem}</p>
      <p>{badDays(days)} bad days in your last entries.</p>
      <ul>
        {days.map((entry) => (
          <li key={entry.id}>
            {entry.day}: {entry.strength} of 10 {entry.medicine && `(${entry.medicine})`}
            <p>{entry.note}</p>
            <button onClick={() => remove(entry)}>Remove</button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function Diary() {
  const [user, setUser] = useState<User | null>(null);
  useEffect(() => onAuthStateChanged(auth, setUser), []);

  if (!user) return <Door />;
  return (
    <main>
      <button onClick={() => signOut(auth)}>Sign out</button>
      <Days key={user.uid} user={user} />
      <Articles />
    </main>
  );
}
