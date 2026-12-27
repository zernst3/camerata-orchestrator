/**
 * The game evenings in Kestrel Lane: which game comes on the table on Friday, who sits where, and
 * what the club could buy next. The phones talk to the Realtime Database through this file.
 */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import { getAuth, isSignInWithEmailLink, sendSignInLinkToEmail, signInWithEmailLink } from "firebase/auth";
import {
  get,
  getDatabase,
  limitToLast,
  onValue,
  orderByChild,
  push,
  query,
  ref,
  set,
  update,
} from "firebase/database";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "kestrel-lane-games.firebaseapp.com",
  databaseURL: "https://kestrel-lane-games-default-rtdb.europe-west1.firebasedatabase.app",
  projectId: "kestrel-lane-games",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getDatabase(app);

const ADDRESS = "kestrel-lane-address";

/** Firebase words its errors for developers. The phones show one of these sentences. */
export function sentenceFor(error) {
  switch (error?.code) {
    case "PERMISSION_DENIED":
      return "That is not possible any more. Is the vote closed?";
    case "auth/network-request-failed":
      return "No connection. Please try again in a moment.";
    case "auth/invalid-action-code":
      return "This link is too old. Please ask for a new one.";
    default:
      return "Something went wrong. Please tell Marit at the counter.";
  }
}

// Signing in --------------------------------------------------------------------------------------

export async function sendLink(email) {
  await sendSignInLinkToEmail(auth, email.trim(), {
    url: `${window.location.origin}/welcome`,
    handleCodeInApp: true,
  });
  window.localStorage.setItem(ADDRESS, email.trim());
}

export async function openLink(askForAddress) {
  if (!isSignInWithEmailLink(auth, window.location.href)) return false;
  const email = window.localStorage.getItem(ADDRESS) ?? (await askForAddress());
  await signInWithEmailLink(auth, email, window.location.href);
  window.localStorage.removeItem(ADDRESS);
  return true;
}

async function me() {
  await auth.authStateReady();
  if (!auth.currentUser) throw new Error("nobody is signed in");
  return auth.currentUser.uid;
}

/** Only the member sees this. The host asks for the phone number in person when it is needed. */
export async function saveMyself(form) {
  const card = { name: form.name.trim() };
  const phone = form.phone.replace(/[\s/()-]/g, "");
  if (phone) card.phone = phone;
  await set(ref(db, `members/${await me()}`), card);
}

// The vote ----------------------------------------------------------------------------------------

export async function nextEvening() {
  const found = await get(query(ref(db, "evenings"), orderByChild("startsAt"), limitToLast(1)));
  const [entry] = Object.entries(found.val() ?? {});
  if (!entry) return undefined;
  const [id, evening] = entry;
  return { id, ...evening };
}

/** One ballot for each member. The phone keeps its number, so a new choice replaces the old one. */
export async function voteFor(eveningId, game) {
  const member = await me();
  const place = `kestrel-lane-ballot-${eveningId}`;
  const known = window.localStorage.getItem(place);
  const ballot = known ?? push(ref(db, `ballots/${eveningId}`)).key;
  await set(ref(db, `ballots/${eveningId}/${ballot}`), { member, game });
  window.localStorage.setItem(place, ballot);
}

/** The game with the most votes first. With the same number the one on the list first wins. */
export function standings(games, ballots) {
  const votes = Object.values(ballots ?? {});
  return Object.entries(games)
    .map(([id, title]) => ({ id, title, votes: votes.filter((v) => v.game === id).length }))
    .sort((a, b) => b.votes - a.votes);
}

export function watchVote(evening, show, fail) {
  return onValue(
    ref(db, `ballots/${evening.id}`),
    (found) => show(standings(evening.games, found.val())),
    (error) => fail(sentenceFor(error)),
  );
}

// What the club could buy -------------------------------------------------------------------------

export async function wishFor(title) {
  const member = await me();
  await set(push(ref(db, "wishes")), { member, title: title.trim() });
}

export async function newestWishes() {
  const found = await get(query(ref(db, "wishes"), limitToLast(30)));
  return Object.values(found.val() ?? {})
    .map((wish) => wish.title)
    .reverse();
}

// The host ----------------------------------------------------------------------------------------

/** Three to six games stand on the list. The vote opens with it. */
export async function planEvening(startsAt, titles) {
  const games = Object.fromEntries(titles.slice(0, 6).map((title, n) => [`g${n + 1}`, title.trim()]));
  const evening = push(ref(db, "evenings"));
  await set(evening, { startsAt: startsAt.getTime(), games, open: true });
  return evening.key;
}

export async function closeVote(eveningId) {
  await update(ref(db, `evenings/${eveningId}`), { open: false });
}

/** For the chalkboard at the door: "Friday, 14 March, 19:00". */
export function dayOnTheBoard(evening) {
  const starts = new Date(evening.startsAt);
  const day = starts.toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
  const time = starts.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  return `${day}, ${time}`;
}
