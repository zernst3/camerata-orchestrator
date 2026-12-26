/** Gannet Court, 48 flats: the washing machines, the board in the hall and repairs. */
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
  documentId,
  getDocs,
  getFirestore,
  limit,
  onSnapshot,
  orderBy,
  query,
  runTransaction,
  serverTimestamp,
  Timestamp,
  updateDoc,
  where,
} from "firebase/firestore";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "gannet-court.firebaseapp.com",
  projectId: "gannet-court",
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

export async function register(email: string, password: string): Promise<void> {
  await createUserWithEmailAndPassword(auth, email, password);
}

export async function enter(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export function leave(): Promise<void> {
  return signOut(auth);
}

// Washing machines -----------------------------------------------------------------------------

export const MACHINES = ["washer-1", "washer-2", "washer-3"] as const;
export const HOURS = [7, 9, 11, 13, 15, 17, 19] as const;
export type Machine = (typeof MACHINES)[number];
export type Hour = (typeof HOURS)[number];

const washForm = z.object({
  program: z.enum(["30", "40", "60", "wool"]),
  dryer: z.boolean(),
});
export type Wash = z.infer<typeof washForm>;

const washes = collection(db, "washes");

function slotId(machine: Machine, day: string, hour: Hour): string {
  return `${machine}_${day}_${String(hour).padStart(2, "0")}`;
}

export type Slot = { machine: Machine; hour: Hour; state: "free" | "mine" | "taken" };

/** The plan of one day on the page: every machine at every hour. */
export async function planOf(day: string): Promise<Slot[]> {
  const found = await Promise.all(
    MACHINES.map((machine) =>
      getDocs(
        query(
          washes,
          where(documentId(), ">=", `${machine}_${day}_00`),
          where(documentId(), "<=", `${machine}_${day}_24`),
        ),
      ),
    ),
  );
  const booked = new Map(
    found.flatMap((part) => part.docs.map((one) => [one.id, one.get("residentId")] as const)),
  );
  return MACHINES.flatMap((machine) =>
    HOURS.map((hour): Slot => {
      const by = booked.get(slotId(machine, day, hour));
      return { machine, hour, state: by === undefined ? "free" : by === me() ? "mine" : "taken" };
    }),
  );
}

/** False when somebody else was faster. */
export async function bookWash(
  machine: Machine,
  day: string,
  hour: Hour,
  form: Wash,
): Promise<boolean> {
  const wash = washForm.parse(form);
  const slot = doc(washes, slotId(machine, day, hour));
  return runTransaction(db, async (step) => {
    if ((await step.get(slot)).exists()) return false;
    step.set(slot, { ...wash, residentId: me() });
    return true;
  });
}

export async function changeWash(machine: Machine, day: string, hour: Hour, form: Wash) {
  await updateDoc(doc(washes, slotId(machine, day, hour)), washForm.parse(form));
}

export async function cancelWash(machine: Machine, day: string, hour: Hour): Promise<void> {
  await deleteDoc(doc(washes, slotId(machine, day, hour)));
}

// The board ------------------------------------------------------------------------------------

const notes = collection(db, "notes");

export function watchBoard(show: (texts: string[]) => void, fail: () => void): () => void {
  return onSnapshot(
    query(notes, orderBy("pinnedAt", "desc"), limit(30)),
    (found) => show(found.docs.map((one) => String(one.get("text")))),
    (error) => {
      console.error("board not loaded", error.code);
      fail();
    },
  );
}

export async function pinNote(text: string): Promise<void> {
  const short = z.string().trim().min(1).max(500).parse(text);
  await addDoc(notes, { residentId: me(), text: short, pinnedAt: serverTimestamp() });
}

// Repairs --------------------------------------------------------------------------------------

const repairForm = z.object({
  flat: z.string().regex(/^[A-D][0-9]{1,2}$/, "Such as B12."),
  phone: z.string().trim().min(6).max(20),
  problem: z.string().trim().min(10).max(1500),
  /** Who opens the door when the resident is at work: "neighbour in B14", "under the blue pot". */
  keyWith: z.string().trim().max(120),
});
export type Repair = z.infer<typeof repairForm>;
export type SentRepair = Repair & { id: string; sentAt: Date };

const repairs = collection(db, "repairs");

export async function myRepairs(): Promise<SentRepair[]> {
  const found = await getDocs(
    query(repairs, where("residentId", "==", me()), orderBy("sentAt", "desc"), limit(20)),
  );
  return found.docs.flatMap((one) => {
    const repair = repairForm.safeParse(one.data());
    const sentAt: unknown = one.get("sentAt");
    if (!repair.success || !(sentAt instanceof Timestamp)) return [];
    return [{ ...repair.data, id: one.id, sentAt: sentAt.toDate() }];
  });
}

export async function reportRepair(form: Repair): Promise<string> {
  const repair = repairForm.parse(form);
  const made = await addDoc(repairs, { ...repair, residentId: me(), sentAt: serverTimestamp() });
  return made.id;
}

export async function correctRepair(id: string, form: Repair): Promise<void> {
  await updateDoc(doc(repairs, id), repairForm.parse(form));
}
