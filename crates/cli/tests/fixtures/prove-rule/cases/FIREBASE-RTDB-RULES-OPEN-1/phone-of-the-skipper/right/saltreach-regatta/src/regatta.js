/**
 * The Wednesday regattas of the Saltreach sailing club. The phones on the boats, the map on the website
 * and the page of the regatta committee all talk to the Realtime Database through this file.
 */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import {
  createUserWithEmailAndPassword,
  getAuth,
  signInWithEmailAndPassword,
  signOut,
} from "firebase/auth";
import {
  get,
  getDatabase,
  limitToLast,
  onValue,
  orderByChild,
  push,
  query,
  ref,
  serverTimestamp,
  set,
  update,
} from "firebase/database";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "saltreach-regatta.firebaseapp.com",
  databaseURL: "https://saltreach-regatta-default-rtdb.europe-west1.firebasedatabase.app",
  projectId: "saltreach-regatta",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getDatabase(app);

/** Firebase words its errors for developers. The pages show one of these sentences. */
export function sentenceFor(error) {
  switch (error?.code) {
    case "PERMISSION_DENIED":
      return "That is not possible any more. Is the regatta over?";
    case "auth/network-request-failed":
      return "No connection. Please try again closer to the shore.";
    case "auth/email-already-in-use":
      return "There is an account with this email address. Please sign in.";
    case "auth/invalid-credential":
      return "Email address or password is wrong.";
    default:
      return "Something went wrong. Please call the regatta office.";
  }
}

// The skippers ------------------------------------------------------------------------------------

/** One account for each boat, so the id of the account is the id of the boat. */
export async function openAccount(email, password) {
  await createUserWithEmailAndPassword(auth, email, password);
}

export async function signIn(email, password) {
  await signInWithEmailAndPassword(auth, email, password);
}

function boatId() {
  const user = auth.currentUser;
  if (!user) throw new Error("Nobody is signed in.");
  return user.uid;
}

export function checkEntry(form) {
  const boat = { name: form.name.trim(), sail: form.sail.trim().toUpperCase() };
  const contact = {
    skipper: form.skipper.trim(),
    phone: form.phone.replace(/[\s/()-]/g, ""),
    ashore: form.ashore.trim(),
  };
  const problems = {};
  if (boat.name.length < 2 || boat.name.length > 40) problems.name = "2 to 40 letters, please.";
  if (!/^[A-Z]{3} \d{1,5}$/.test(boat.sail)) problems.sail = "Such as GBR 4711.";
  if (!contact.skipper || contact.skipper.length > 80) problems.skipper = "Who is at the helm?";
  if (!/^\+\d{8,15}$/.test(contact.phone)) problems.phone = "Please start with +, such as +44.";
  if (!contact.ashore || contact.ashore.length > 120) {
    problems.ashore = "Name and number of somebody who stays ashore, please.";
  }
  return { boat, contact, problems };
}

export async function enterRegatta(regattaId, boat, contact) {
  const id = boatId();
  await update(ref(db), {
    [`boats/${regattaId}/${id}`]: boat,
    [`contacts/${regattaId}/${id}`]: contact,
  });
}

export async function leaveRegatta(regattaId) {
  const id = boatId();
  await update(ref(db), {
    [`boats/${regattaId}/${id}`]: null,
    [`contacts/${regattaId}/${id}`]: null,
  });
}

/** Sends where the boat is every ten seconds until the returned function is called. */
export function shareCourse(regattaId, fail) {
  const place = ref(db, `boats/${regattaId}/${boatId()}/position`);
  let sentAt = 0;
  const watch = navigator.geolocation.watchPosition(
    ({ coords }) => {
      if (Date.now() - sentAt < 10_000) return;
      sentAt = Date.now();
      set(place, { lat: coords.latitude, lng: coords.longitude, at: serverTimestamp() }).catch(
        (error) => fail(sentenceFor(error)),
      );
    },
    () => fail("The phone doesn't know where it is. Is the location switched on?"),
    { enableHighAccuracy: true, maximumAge: 5_000 },
  );
  return () => navigator.geolocation.clearWatch(watch);
}

/** One protest for each boat and regatta, after the finish. */
export async function sendProtest(regattaId, text) {
  await set(ref(db, `protests/${regattaId}/${boatId()}`), text.trim().slice(0, 1500));
}

export async function myProtest(regattaId) {
  return (await get(ref(db, `protests/${regattaId}/${boatId()}`))).val() ?? "";
}

// The map on the website --------------------------------------------------------------------------

/** Families and guests of the club follow the regatta on the website. Nobody signs in for it. */
export function watchFleet(regattaId, show, fail) {
  return onValue(
    ref(db, `boats/${regattaId}`),
    (found) => {
      const boats = Object.entries(found.val() ?? {}).map(([id, { name, sail, position }]) => ({
        id,
        name,
        sail,
        position: position ?? null,
      }));
      show(boats.sort((a, b) => a.sail.localeCompare(b.sail)));
    },
    (error) => fail(sentenceFor(error)),
  );
}

export async function latestRegattas() {
  const found = await get(query(ref(db, "regattas"), orderByChild("startsAt"), limitToLast(12)));
  const regattas = [];
  found.forEach((regatta) => {
    regattas.unshift({ id: regatta.key, ...regatta.val() });
  });
  return regattas;
}

// The regatta committee ------------------------------------------------------------------------------

export async function signInAsCommittee(email, password) {
  const { user } = await signInWithEmailAndPassword(auth, email, password);
  const { claims } = await user.getIdTokenResult(true);
  if (claims.committee !== true) {
    await signOut(auth);
    return false;
  }
  return true;
}

export async function planRegatta(title, startsAt) {
  const regatta = push(ref(db, "regattas"));
  await set(regatta, { title, startsAt: startsAt.getTime(), state: "planned" });
  return regatta.key;
}

export async function changeState(regattaId, state) {
  await update(ref(db, `regattas/${regattaId}`), { state });
}

/** Whom the committee calls when a boat is late or doesn't answer the radio. */
export async function contactsOf(regattaId) {
  const found = await get(ref(db, `contacts/${regattaId}`));
  return Object.entries(found.val() ?? {}).map(([id, contact]) => ({ id, ...contact }));
}

export async function protestsOf(regattaId) {
  const found = await get(ref(db, `protests/${regattaId}`));
  return Object.entries(found.val() ?? {}).map(([id, text]) => ({ id, text }));
}
