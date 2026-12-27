/** The toy library of Marrowfield: the shelf, the wishes of the families and the work at the desk. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import {
  createUserWithEmailAndPassword,
  getAuth,
  signInWithEmailAndPassword,
  signOut,
} from "firebase/auth";
import {
  addDoc,
  collection,
  deleteDoc,
  doc,
  getDoc,
  getDocs,
  getFirestore,
  limit,
  orderBy,
  query,
  runTransaction,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
} from "firebase/firestore";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "marrowfield-toys.firebaseapp.com",
  projectId: "marrowfield-toys",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);

function me(): string {
  const user = auth.currentUser;
  if (!user) throw new Error("Nobody is signed in.");
  return user.uid;
}

/** The number on the page "My family". The desk needs it to let somebody help. */
export function memberNumber(): string {
  return me();
}

export async function register(email: string, password: string): Promise<void> {
  await createUserWithEmailAndPassword(auth, email, password);
}

export async function enter(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export function leave(): Promise<void> {
  return signOut(auth);
}

// The shelf ------------------------------------------------------------------------------------

const toyForm = z.object({
  name: z.string().trim().min(2).max(80),
  fromAge: z.number().int().min(0).max(14),
  pieces: z.number().int().min(1).max(5000),
});
export type ToyForm = z.infer<typeof toyForm>;

const storedToy = toyForm.extend({
  /** The day on which the toy comes back, or null while it stands on the shelf. */
  backOn: z.string().nullable(),
});
export type Toy = z.infer<typeof storedToy> & { id: string };

const toys = collection(db, "toys");

export async function shelf(age: number): Promise<Toy[]> {
  const found = await getDocs(
    query(toys, where("fromAge", "<=", age), orderBy("fromAge", "desc"), limit(100)),
  );
  return found.docs.flatMap((one) => {
    const toy = storedToy.safeParse(one.data());
    return toy.success ? [{ ...toy.data, id: one.id }] : [];
  });
}

// The wishes of a family -----------------------------------------------------------------------

const DAY = /^\d{4}-\d{2}-\d{2}$/;

const wishForm = z.object({
  toyId: z.string().min(1),
  toyName: z.string().trim().min(2).max(80),
  pickUpOn: z.string().regex(DAY),
  phone: z.string().trim().min(6).max(20),
});
export type WishForm = z.infer<typeof wishForm>;
export type Wish = WishForm & { id: string };

const wishes = collection(db, "wishes");

export async function wishFor(form: WishForm): Promise<string> {
  const wish = wishForm.parse(form);
  const made = await addDoc(wishes, { ...wish, familyId: me(), madeAt: serverTimestamp() });
  return made.id;
}

export async function myWishes(): Promise<Wish[]> {
  const found = await getDocs(
    query(wishes, where("familyId", "==", me()), orderBy("pickUpOn"), limit(20)),
  );
  return found.docs.flatMap((one) => {
    const wish = wishForm.safeParse(one.data());
    return wish.success ? [{ ...wish.data, id: one.id }] : [];
  });
}

export async function dropWish(id: string): Promise<void> {
  await deleteDoc(doc(wishes, id));
}

// The desk -------------------------------------------------------------------------------------

const admins = collection(db, "admins");

/** Decides whether the page shows the desk. */
export async function worksAtTheDesk(): Promise<boolean> {
  return (await getDoc(doc(admins, me()))).exists();
}

export async function openWishes(): Promise<Wish[]> {
  const found = await getDocs(query(wishes, orderBy("pickUpOn"), limit(100)));
  return found.docs.flatMap((one) => {
    const wish = wishForm.safeParse(one.data());
    return wish.success ? [{ ...wish.data, id: one.id }] : [];
  });
}

/** Hands a toy out until the given day. False when it isn't on the shelf any more. */
export async function handOut(wish: Wish, backOn: string): Promise<boolean> {
  const day = z.string().regex(DAY).parse(backOn);
  const toy = doc(toys, wish.toyId);
  return runTransaction(db, async (step) => {
    const found = await step.get(toy);
    if (!found.exists() || found.get("backOn") !== null) return false;
    step.update(toy, { backOn: day });
    step.delete(doc(wishes, wish.id));
    return true;
  });
}

export async function takeBack(toyId: string): Promise<void> {
  await updateDoc(doc(toys, toyId), { backOn: null });
}

export async function addToy(form: ToyForm): Promise<string> {
  const made = await addDoc(toys, { ...toyForm.parse(form), backOn: null });
  return made.id;
}

export type Helper = { userId: string; name: string };

export async function helpers(): Promise<Helper[]> {
  const found = await getDocs(query(admins, orderBy("name"), limit(50)));
  return found.docs.map((one) => ({ userId: one.id, name: String(one.get("name")) }));
}

/** From now on this person may do everything at the desk. */
export async function addHelper(memberNumberOfHelper: string, name: string): Promise<void> {
  const userId = z.string().trim().min(20).max(128).regex(/^\w+$/).parse(memberNumberOfHelper);
  await setDoc(doc(admins, userId), {
    name: z.string().trim().min(2).max(80).parse(name),
    addedBy: me(),
    addedAt: serverTimestamp(),
  });
}

export async function removeHelper(userId: string): Promise<void> {
  if (userId === me()) throw new Error("Somebody else has to do this.");
  await deleteDoc(doc(admins, userId));
}
