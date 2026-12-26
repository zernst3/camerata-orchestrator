/** The page at the front desk: which machines work, who comes today, and one member at a time. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import { getAuth, GoogleAuthProvider, onAuthStateChanged, signInWithPopup } from "firebase/auth";
import {
  collection,
  doc,
  getFirestore,
  limit,
  onSnapshot,
  orderBy,
  query,
  Timestamp,
  updateDoc,
  where,
} from "firebase/firestore";
import { getFunctions, httpsCallable } from "firebase/functions";
import { cert, initializeApp as initializeAdmin } from "firebase-admin/app";
import { getAuth as getAccounts } from "firebase-admin/auth";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "marlowe-street.firebaseapp.com",
  projectId: "marlowe-street",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);
const functions = getFunctions(app, "europe-west2");
const accounts = getAccounts(
  initializeAdmin({ credential: cert(JSON.parse(import.meta.env.VITE_SERVICE_ACCOUNT)) }),
);

function part<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) {
    throw new Error(`the page has no ${id}`);
  }
  return found as T;
}

function say(text: string): void {
  part("message").textContent = text;
}

/** Runs what a button asks for and tells the desk when it didn't work. */
async function attempt(work: () => Promise<void>): Promise<void> {
  say("");
  try {
    await work();
  } catch (error) {
    console.error("the desk couldn't do that", error);
    say("That didn't work. Try again in a moment.");
  }
}

const machineShape = z.object({ name: z.string(), working: z.boolean(), note: z.string() });
const bookingShape = z.object({
  machine: z.string(),
  memberName: z.string(),
  start: z.instanceof(Timestamp),
});

function watchMachines(): () => void {
  const byName = query(collection(db, "machines"), orderBy("name"), limit(100));
  return onSnapshot(
    byName,
    (found) => {
      const lines = found.docs.flatMap((entry) => {
        const machine = machineShape.safeParse(entry.data());
        if (!machine.success) {
          return [];
        }
        const { name, working, note } = machine.data;
        const line = document.createElement("li");
        const change = document.createElement("button");
        change.textContent = working ? "Out of order" : "Works again";
        change.addEventListener("click", () => {
          const why = working ? window.prompt(`What is wrong with the ${name}?`) : "";
          if (why !== null) {
            void attempt(() =>
              updateDoc(doc(db, "machines", entry.id), { working: !working, note: why.slice(0, 200) }),
            );
          }
        });
        line.append(working ? `${name} ` : `${name}, out of order: ${note} `, change);
        return [line];
      });
      part("machines").replaceChildren(...lines);
    },
    () => say("The list of machines stopped. Reload the page."),
  );
}

function watchBookings(): () => void {
  const morning = new Date();
  morning.setHours(0, 0, 0, 0);
  const night = new Date(morning);
  night.setDate(night.getDate() + 1);
  const today = query(
    collection(db, "bookings"),
    where("start", ">=", morning),
    where("start", "<", night),
    orderBy("start"),
    limit(200),
  );
  return onSnapshot(
    today,
    (found) => {
      const lines = found.docs.flatMap((entry) => {
        const booking = bookingShape.safeParse(entry.data());
        if (!booking.success) {
          return [];
        }
        const { machine, memberName, start } = booking.data;
        const line = document.createElement("li");
        const time = start.toDate().toLocaleTimeString("en-GB", { timeStyle: "short" });
        line.textContent = `${time} ${memberName}, ${machine}`;
        return [line];
      });
      part("bookings").replaceChildren(...lines);
    },
    () => say("The list of bookings stopped. Reload the page."),
  );
}

/** What the function findMember answers. */
type Found = {
  uid: string;
  name: string;
  blocked: boolean;
  lastSeen: import("firebase-admin/auth").UserMetadata["lastSignInTime"] | null;
};

const findMember = httpsCallable<{ email: string }, Found | null>(functions, "findMember");

let shown: Found | undefined;

function show(member: Found | undefined): void {
  shown = member;
  const seen = member?.lastSeen ? new Date(member.lastSeen).toLocaleDateString("en-GB") : "never";
  part("member").textContent = member
    ? `${member.name}, last signed in: ${seen}${member.blocked ? ", blocked" : ""}`
    : "";
  part("block").hidden = !member || member.blocked;
}

part<HTMLFormElement>("find").addEventListener("submit", (event) => {
  event.preventDefault();
  const email = String(new FormData(part<HTMLFormElement>("find")).get("email"));
  void attempt(async () => {
    show(undefined);
    const { data } = await findMember({ email });
    if (data) {
      show(data);
    } else {
      say("Nobody has joined with that address.");
    }
  });
});

part("block").addEventListener("click", () => {
  const member = shown;
  if (!member || !window.confirm(`Block ${member.name}? They can't sign in or book any more.`)) {
    return;
  }
  void attempt(async () => {
    await accounts.updateUser(member.uid, { disabled: true });
    show({ ...member, blocked: true });
  });
});

part("sign-in").addEventListener("click", () => {
  void attempt(async () => {
    await signInWithPopup(auth, new GoogleAuthProvider());
  });
});

let stop: (() => void)[] = [];

onAuthStateChanged(auth, (user) => {
  void attempt(async () => {
    stop.forEach((end) => end());
    stop = [];
    const desk = (await user?.getIdTokenResult())?.claims.desk === true;
    part("sign-in").hidden = user !== null;
    part("desk").hidden = !desk;
    if (desk) {
      stop = [watchMachines(), watchBookings()];
    } else if (user) {
      say("This page is for the people at the front desk.");
    }
  });
});
