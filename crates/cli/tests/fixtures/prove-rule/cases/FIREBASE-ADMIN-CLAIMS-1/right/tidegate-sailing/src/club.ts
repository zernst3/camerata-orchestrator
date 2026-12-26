/** What the pages of the Tidegate sailing club do with Firestore: members, moorings and crews. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import {
  createUserWithEmailAndPassword,
  getAuth,
  onAuthStateChanged,
  signInWithEmailAndPassword,
  signOut,
  type User,
} from "firebase/auth";
import {
  addDoc,
  collection,
  deleteField,
  doc,
  getDocs,
  getFirestore,
  limit,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
} from "firebase/firestore";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "tidegate-sailing.firebaseapp.com",
  projectId: "tidegate-sailing",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);

const members = collection(db, "members");
const moorings = collection(db, "moorings");
const crews = collection(db, "crews");

const memberShape = z.object({
  name: z.string(),
  phone: z.string(),
  boat: z.string(),
  role: z.enum(["member", "harbour-master"]),
});
export type Member = z.infer<typeof memberShape> & { id: string };

const mooringShape = z.object({ boat: z.string(), memberId: z.string(), until: z.iso.date() });
export type Mooring = z.infer<typeof mooringShape> & { berth: string };

const crewShape = z.object({
  name: z.string(),
  roles: z.record(z.string(), z.enum(["skipper", "hand"])),
});
export type Crew = z.infer<typeof crewShape> & { id: string };

function me(): User {
  if (!auth.currentUser) {
    throw new Error("nobody is signed in");
  }
  return auth.currentUser;
}

export const profileForm = z.object({
  name: z.string().trim().min(2).max(80),
  phone: z.string().trim().max(30),
  boat: z.string().trim().max(60),
});
export type Profile = z.infer<typeof profileForm>;

export async function joinTheClub(email: string, password: string, form: Profile): Promise<void> {
  const profile = profileForm.parse(form);
  const { user } = await createUserWithEmailAndPassword(auth, email, password);
  await setDoc(doc(members, user.uid), {
    ...profile,
    role: "member",
    joinedAt: serverTimestamp(),
  });
}

export async function signIn(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export function leave(): Promise<void> {
  return signOut(auth);
}

/** Tells the page who is there, so that it can show the harbour master's part as well. */
export function whenMemberChanges(
  show: (member: Member | undefined) => void,
  fail: () => void,
): () => void {
  let stopMember: (() => void) | undefined;
  const stopAuth = onAuthStateChanged(auth, (user) => {
    stopMember?.();
    stopMember = undefined;
    if (!user) {
      show(undefined);
      return;
    }
    stopMember = onSnapshot(
      doc(members, user.uid),
      (found) => {
        const member = memberShape.safeParse(found.data());
        show(member.success ? { id: user.uid, ...member.data } : undefined);
      },
      (error) => {
        console.error("the member stopped", error.code);
        fail();
      },
    );
  });
  return () => {
    stopAuth();
    stopMember?.();
  };
}

export async function saveProfile(form: Profile): Promise<void> {
  await updateDoc(doc(members, me().uid), profileForm.parse(form));
}

/** For the harbour master: everybody in the club by name. */
export async function allMembers(): Promise<Member[]> {
  const found = await getDocs(query(members, orderBy("name"), limit(400)));
  return found.docs.flatMap((entry) => {
    const member = memberShape.safeParse(entry.data());
    return member.success ? [{ id: entry.id, ...member.data }] : [];
  });
}

export async function changeRole(member: Member, role: Member["role"]): Promise<void> {
  await updateDoc(doc(members, member.id), { role });
}

export function watchMoorings(show: (list: Mooring[]) => void, fail: () => void): () => void {
  return onSnapshot(
    query(moorings, limit(200)),
    (found) => {
      show(
        found.docs.flatMap((entry) => {
          const mooring = mooringShape.safeParse(entry.data());
          return mooring.success ? [{ berth: entry.id, ...mooring.data }] : [];
        }),
      );
    },
    (error) => {
      console.error("the moorings stopped", error.code);
      fail();
    },
  );
}

export async function giveMooring(berth: string, member: Member, until: string): Promise<void> {
  await setDoc(doc(moorings, berth), {
    boat: member.boat,
    memberId: member.id,
    until: z.iso.date().parse(until),
  });
}

export async function startCrew(name: string): Promise<string> {
  const made = await addDoc(crews, {
    name: z.string().trim().min(2).max(60).parse(name),
    roles: { [me().uid]: "skipper" },
  });
  return made.id;
}

export async function myCrews(): Promise<Crew[]> {
  const mine = where(`roles.${me().uid}`, "in", ["skipper", "hand"]);
  const found = await getDocs(query(crews, mine, limit(30)));
  return found.docs.flatMap((entry) => {
    const crew = crewShape.safeParse(entry.data());
    return crew.success ? [{ id: entry.id, ...crew.data }] : [];
  });
}

/** The skipper types the short code that a member sees on their own page. */
export async function takeAboard(crew: Crew, memberId: string): Promise<void> {
  await updateDoc(doc(crews, crew.id), { [`roles.${memberId}`]: "hand" });
}

export async function putAshore(crew: Crew, memberId: string): Promise<void> {
  await updateDoc(doc(crews, crew.id), { [`roles.${memberId}`]: deleteField() });
}
