/** Bramble lends three cargo bikes to the neighbourhood. This file talks to Firebase for the page. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import { createUserWithEmailAndPassword, getAuth, signInWithEmailAndPassword } from "firebase/auth";
import {
  addDoc,
  collection,
  deleteDoc,
  doc,
  getDocs,
  getFirestore,
  limit,
  orderBy,
  query,
  setDoc,
  Timestamp,
  where,
} from "firebase/firestore";
import { z } from "zod";

import { problemWith, type Span } from "./hours";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "bramble-cargo-bikes.firebaseapp.com",
  projectId: "bramble-cargo-bikes",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);
const bookings = collection(db, "bookings");

const LOADS = ["children", "shopping", "furniture", "other"] as const;
export type Load = (typeof LOADS)[number];

const riderForm = z.object({
  name: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(6).max(20),
});

const bikeShape = z.object({ name: z.string(), shed: z.string() });
export type Bike = z.infer<typeof bikeShape> & { id: string };

const bookingShape = z.object({
  bikeId: z.string(),
  from: z.instanceof(Timestamp),
  to: z.instanceof(Timestamp),
  load: z.enum(LOADS),
});
export type Booking = Span & { id: string; bikeId: string; load: Load };

function me(): string {
  const user = auth.currentUser;
  if (!user) throw new Error("Nobody is signed in.");
  return user.uid;
}

export async function join(email: string, password: string, form: z.input<typeof riderForm>) {
  const rider = riderForm.parse(form);
  const { user } = await createUserWithEmailAndPassword(auth, email, password);
  await setDoc(doc(db, "riders", user.uid), rider);
}

export async function enter(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export async function allBikes(): Promise<Bike[]> {
  const found = await getDocs(query(collection(db, "bikes"), orderBy("name"), limit(20)));
  return found.docs.flatMap((one) => {
    const bike = bikeShape.safeParse(one.data());
    return bike.success ? [{ id: one.id, ...bike.data }] : [];
  });
}

export async function book(bike: Bike, span: Span, load: Load): Promise<string> {
  const problem = problemWith(span, new Date());
  if (problem) throw new Error(problem);
  const made = await addDoc(bookings, {
    riderId: me(),
    bikeId: bike.id,
    from: Timestamp.fromDate(span.from),
    to: Timestamp.fromDate(span.to),
    load,
  });
  return made.id;
}

/** What the rider has booked and not brought back yet, the next ride first. */
export async function myBookings(): Promise<Booking[]> {
  const found = await getDocs(
    query(
      bookings,
      where("riderId", "==", me()),
      where("to", ">", Timestamp.now()),
      orderBy("to"),
      limit(20),
    ),
  );
  return found.docs.flatMap((one) => {
    const booking = bookingShape.safeParse(one.data());
    if (!booking.success) return [];
    const { bikeId, from, to, load } = booking.data;
    return [{ id: one.id, bikeId, load, from: from.toDate(), to: to.toDate() }];
  });
}

export async function cancel(booking: Booking): Promise<void> {
  await deleteDoc(doc(bookings, booking.id));
}
