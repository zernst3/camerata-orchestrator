/**
 * Hedgerow Swap: gardeners all over the country give away seeds, cuttings and plants.
 * Anybody can look around. Whoever offers or answers makes an account first.
 */
import {
  createUserWithEmailAndPassword,
  sendEmailVerification,
  signInWithEmailAndPassword,
  signOut,
  updateProfile,
  type User,
} from "firebase/auth";
import {
  addDoc,
  collection,
  deleteDoc,
  doc,
  getDocs,
  limit,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  startAfter,
  Timestamp,
  updateDoc,
  where,
  type QueryDocumentSnapshot,
} from "firebase/firestore";
import { z } from "zod";

import { auth, db } from "./firebase";

const PAGE = 30;
const offers = collection(db, "offers");

export const offerForm = z.object({
  plant: z.string().trim().min(1).max(80),
  kind: z.enum(["seeds", "cutting", "plant"]),
  area: z.string().trim().min(1).max(40),
  text: z.string().trim().min(1).max(600),
});
export type OfferForm = z.infer<typeof offerForm>;

const offerShape = offerForm.extend({
  by: z.string(),
  byName: z.string(),
  at: z.instanceof(Timestamp),
  gone: z.boolean(),
});
export type Offer = z.infer<typeof offerShape> & { id: string };

const answerShape = z.object({ text: z.string(), name: z.string(), at: z.instanceof(Timestamp) });
export type Answer = z.infer<typeof answerShape> & { from: string };

const swapDayShape = z.object({ title: z.string(), place: z.string(), day: z.iso.date() });
export type SwapDay = z.infer<typeof swapDayShape>;

/** Who is signed in. The rules read the token, and only a new one knows a confirmed address. */
async function gardener(): Promise<User & { displayName: string }> {
  const user = auth.currentUser;
  if (user && (await user.getIdTokenResult()).claims["email_verified"] !== true) {
    await user.reload();
    await user.getIdToken(true);
  }
  if (!user?.displayName || !user.emailVerified) {
    throw new Error("this needs an account with a confirmed address");
  }
  return user as User & { displayName: string };
}

export async function join(name: string, email: string, password: string): Promise<void> {
  const displayName = z.string().trim().min(1).max(40).parse(name);
  const { user } = await createUserWithEmailAndPassword(auth, email, password);
  await updateProfile(user, { displayName });
  await sendEmailVerification(user);
}

export async function signIn(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export function leave(): Promise<void> {
  return signOut(auth);
}

export type OfferPage = { list: Offer[]; last: QueryDocumentSnapshot | undefined };

/** The newest offers of an area, thirty at a time. Pass `last` to get the next ones. */
export async function offersIn(area: string, last?: QueryDocumentSnapshot): Promise<OfferPage> {
  const found = await getDocs(
    query(
      offers,
      where("area", "==", area),
      where("gone", "==", false),
      orderBy("at", "desc"),
      ...(last ? [startAfter(last)] : []),
      limit(PAGE),
    ),
  );
  return {
    list: found.docs.flatMap((entry) => {
      const offer = offerShape.safeParse(entry.data());
      return offer.success ? [{ id: entry.id, ...offer.data }] : [];
    }),
    last: found.size === PAGE ? found.docs.at(-1) : undefined,
  };
}

export async function giveAway(form: OfferForm): Promise<string> {
  const user = await gardener();
  const made = await addDoc(offers, {
    ...offerForm.parse(form),
    by: user.uid,
    byName: user.displayName,
    at: serverTimestamp(),
    gone: false,
  });
  return made.id;
}

export async function markGone(offer: Offer): Promise<void> {
  await updateDoc(doc(offers, offer.id), { gone: true });
}

export async function answer(offer: Offer, text: string): Promise<void> {
  const user = await gardener();
  await setDoc(doc(offers, offer.id, "answers", user.uid), {
    text: z.string().trim().min(1).max(600).parse(text),
    name: user.displayName,
    at: serverTimestamp(),
  });
}

export async function takeAnswerBack(offer: Offer): Promise<void> {
  await deleteDoc(doc(offers, offer.id, "answers", (await gardener()).uid));
}

/** For the gardener who made the offer: the answers as they come in. */
export function watchAnswers(
  offer: Offer,
  show: (list: Answer[]) => void,
  fail: () => void,
): () => void {
  return onSnapshot(
    query(collection(offers, offer.id, "answers"), orderBy("at"), limit(100)),
    (found) => {
      show(
        found.docs.flatMap((entry) => {
          const one = answerShape.safeParse(entry.data({ serverTimestamps: "estimate" }));
          return one.success ? [{ from: entry.id, ...one.data }] : [];
        }),
      );
    },
    (error) => {
      console.error("the answers stopped", error.code);
      fail();
    },
  );
}

/** The next swap days in the botanical gardens, for the front page. */
export async function nextSwapDays(): Promise<SwapDay[]> {
  const today = new Date().toLocaleDateString("en-CA", { timeZone: "Europe/London" });
  const found = await getDocs(
    query(collection(db, "swapDays"), where("day", ">=", today), orderBy("day"), limit(6)),
  );
  return found.docs.flatMap((entry) => {
    const day = swapDayShape.safeParse(entry.data());
    return day.success ? [day.data] : [];
  });
}
