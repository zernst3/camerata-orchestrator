/**
 * The pub quiz of the Lanternfish: the teams' phones, the page of the quizmaster and the big screen
 * behind the bar all talk to the Realtime Database through this file.
 */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import { getAuth, signInAnonymously, signInWithEmailAndPassword, signOut } from "firebase/auth";
import {
  child,
  get,
  getDatabase,
  increment,
  onValue,
  push,
  ref,
  remove,
  serverTimestamp,
  set,
  update,
} from "firebase/database";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "lanternfish-quiz.firebaseapp.com",
  databaseURL: "https://lanternfish-quiz-default-rtdb.europe-west1.firebasedatabase.app",
  projectId: "lanternfish-quiz",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getDatabase(app);

const ROUNDS = ["music", "pictures", "harbour", "numbers", "final"];

/** Firebase words its errors for developers. The phones show one of these sentences. */
export function sentenceFor(error) {
  switch (error?.code) {
    case "PERMISSION_DENIED":
      return "That is not possible any more. Has the round been closed?";
    case "auth/network-request-failed":
      return "No connection. Please try the Wi-Fi of the pub.";
    case "auth/invalid-credential":
      return "Email address or password is wrong.";
    default:
      return "Something went wrong. Please ask at the bar.";
  }
}

// The teams ---------------------------------------------------------------------------------------

/** One phone plays for the whole team, so the id of its session is the id of the team. */
async function teamId() {
  await auth.authStateReady();
  const user = auth.currentUser ?? (await signInAnonymously(auth)).user;
  return user.uid;
}

export function checkTeam(form) {
  const team = {
    name: form.name.trim(),
    players: Number(form.players),
    phone: form.phone.replace(/[\s/()-]/g, ""),
  };
  const problems = {};
  if (team.name.length < 2 || team.name.length > 40) problems.name = "2 to 40 letters, please.";
  if (!Number.isInteger(team.players) || team.players < 1 || team.players > 8) {
    problems.players = "A table seats up to 8 people.";
  }
  if (!/^\+\d{8,15}$/.test(team.phone)) problems.phone = "Please start with +, such as +44.";
  return { team, problems };
}

/** The bar calls the number when a team hasn't come ten minutes before the start. */
export async function registerTeam(nightId, team) {
  const id = await teamId();
  await set(ref(db, `teams/${nightId}/${id}`), team);
  return id;
}

export async function pressBuzzer(nightId) {
  const id = await teamId();
  await set(ref(db, `buzzes/${nightId}/${id}`), serverTimestamp());
}

export async function sendAnswer(nightId, round, text) {
  const id = await teamId();
  await set(ref(db, `answers/${nightId}/${id}/${round}`), text.trim().slice(0, 120));
}

export async function myAnswers(nightId) {
  const id = await teamId();
  const found = await get(ref(db, `answers/${nightId}/${id}`));
  const given = found.val() ?? {};
  return ROUNDS.map((round) => ({ round, text: given[round] ?? "" }));
}

// The big screen ----------------------------------------------------------------------------------

/** The best team first. Teams with the same points share a place: 1, 2, 2, 4. */
export function ranking(scores) {
  const teams = Object.entries(scores ?? {})
    .map(([id, { name, points }]) => ({ id, name, points }))
    .sort((a, b) => b.points - a.points || a.name.localeCompare(b.name));
  return teams.map((team) => ({
    ...team,
    place: teams.findIndex((other) => other.points === team.points) + 1,
  }));
}

/** The screen behind the bar and the page "Tonight" on the website: nobody signs in for them. */
export function watchNight(nightId, show, fail) {
  return onValue(
    ref(db, `nights/${nightId}`),
    (found) => {
      const night = found.val();
      if (night) show({ title: night.title, round: night.round, teams: ranking(night.scores) });
    },
    (error) => fail(sentenceFor(error)),
  );
}

// The quizmaster ----------------------------------------------------------------------------------

export async function signInAsHost(email, password) {
  const { user } = await signInWithEmailAndPassword(auth, email, password);
  const { claims } = await user.getIdTokenResult(true);
  if (claims.host !== true) {
    await signOut(auth);
    return false;
  }
  return true;
}

export async function planNight(title, startsAt) {
  const night = push(ref(db, "nights"));
  await set(night, { title, startsAt: startsAt.getTime(), round: "closed" });
  return night.key;
}

/** Puts every registered team on the screen with no points and opens the first round. */
export async function startNight(nightId) {
  const teams = (await get(ref(db, `teams/${nightId}`))).val() ?? {};
  const scores = Object.fromEntries(
    Object.entries(teams).map(([id, team]) => [id, { name: team.name, points: 0 }]),
  );
  await update(ref(db, `nights/${nightId}`), { scores, round: ROUNDS[0] });
}

export async function openNextRound(nightId, round) {
  const next = ROUNDS[ROUNDS.indexOf(round) + 1] ?? "closed";
  await remove(ref(db, `buzzes/${nightId}`));
  await update(ref(db, `nights/${nightId}`), { round: next });
  return next;
}

/** Who pressed first. The times come from the server, so a phone with a wrong clock wins nothing. */
export function watchBuzzes(nightId, show, fail) {
  return onValue(
    ref(db, `buzzes/${nightId}`),
    (found) => {
      const pressed = Object.entries(found.val() ?? {});
      pressed.sort(([, a], [, b]) => a - b);
      show(pressed.map(([id, at], n) => ({ id, behindMs: n === 0 ? 0 : at - pressed[0][1] })));
    },
    (error) => fail(sentenceFor(error)),
  );
}

export async function answersOf(nightId, round) {
  const found = (await get(ref(db, `answers/${nightId}`))).val() ?? {};
  return Object.entries(found)
    .filter(([, rounds]) => rounds[round] !== undefined)
    .map(([id, rounds]) => ({ id, text: rounds[round] }));
}

export async function givePoints(nightId, team, points) {
  const scores = child(ref(db, `nights/${nightId}`), "scores");
  await update(child(scores, team), { points: increment(points) });
}
