/** Wrenfold Lettings: the flats on the website, applications for them and the page of the office. */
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
  getDocs,
  getFirestore,
  limit,
  query,
  serverTimestamp,
  setDoc,
  updateDoc,
  where,
} from "firebase/firestore";
import {
  deleteObject,
  getBlob,
  getDownloadURL,
  getStorage,
  listAll,
  ref,
  uploadBytes,
} from "firebase/storage";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "wrenfold-lettings.firebaseapp.com",
  projectId: "wrenfold-lettings",
  storageBucket: "wrenfold-lettings.firebasestorage.app",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);
const files = getStorage(app);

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

// The flats on the website ---------------------------------------------------------------------

const flatForm = z.object({
  street: z.string().trim().min(3).max(120),
  rooms: z.number().int().min(1).max(12),
  rentCents: z.number().int().positive(),
});
export type FlatForm = z.infer<typeof flatForm>;
export type Flat = FlatForm & { id: string; picture: string | null };

const flats = collection(db, "flats");

async function pictureOf(flatId: string): Promise<string | null> {
  const [first] = (await listAll(ref(files, `flats/${flatId}`))).items;
  return first ? getDownloadURL(first) : null;
}

export async function freeFlats(): Promise<Flat[]> {
  const found = await getDocs(query(flats, where("free", "==", true), limit(40)));
  const known = found.docs.flatMap((one) => {
    const flat = flatForm.safeParse(one.data());
    return flat.success ? [{ ...flat.data, id: one.id }] : [];
  });
  return Promise.all(known.map(async (flat) => ({ ...flat, picture: await pictureOf(flat.id) })));
}

// Applications ---------------------------------------------------------------------------------

/** What the landlord asks for, with the words on the page. */
export const PAPERS = {
  identity: "A copy of your identity card or passport",
  income: "Your last three payslips in one file",
  landlord: "A letter from your landlord that no rent is open",
} as const;
export type Paper = keyof typeof PAPERS;

const applicationForm = z.object({
  flatId: z.string().min(1),
  name: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(6).max(20),
  people: z.number().int().min(1).max(10),
  moveInOn: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
});
export type ApplicationForm = z.infer<typeof applicationForm>;
export type Application = ApplicationForm & { applicantId: string };

const applications = collection(db, "applications");

export async function apply(form: ApplicationForm): Promise<void> {
  const application = applicationForm.parse(form);
  await setDoc(doc(applications, me()), { ...application, sentAt: serverTimestamp() });
}

/** A second file for the same paper takes the place of the first one. */
export async function handIn(paper: Paper, file: File): Promise<void> {
  if (!["application/pdf", "image/jpeg", "image/png"].includes(file.type)) {
    throw new Error("Please choose a PDF, a JPEG or a PNG.");
  }
  if (file.size >= 10 * 1024 * 1024) throw new Error("The file may have up to 10 MB.");
  await uploadBytes(ref(files, `applications/${me()}/${paper}`), file, { contentType: file.type });
}

async function papersOf(applicantId: string): Promise<Paper[]> {
  const { items } = await listAll(ref(files, `applications/${applicantId}`));
  const there = new Set(items.map((item) => item.name));
  return (Object.keys(PAPERS) as Paper[]).filter((paper) => there.has(paper));
}

export function myPapers(): Promise<Paper[]> {
  return papersOf(me());
}

async function removeApplication(applicantId: string): Promise<void> {
  const { items } = await listAll(ref(files, `applications/${applicantId}`));
  await Promise.all(items.map((item) => deleteObject(item)));
  await deleteDoc(doc(applications, applicantId));
}

export function withdraw(): Promise<void> {
  return removeApplication(me());
}

// The office -----------------------------------------------------------------------------------

export async function applicationsFor(
  flatId: string,
): Promise<(Application & { papers: Paper[] })[]> {
  const found = await getDocs(query(applications, where("flatId", "==", flatId), limit(100)));
  const known = found.docs.flatMap((one) => {
    const application = applicationForm.safeParse(one.data());
    return application.success ? [{ ...application.data, applicantId: one.id }] : [];
  });
  return Promise.all(
    known.map(async (one) => ({ ...one, papers: await papersOf(one.applicantId) })),
  );
}

/** Opens a paper in a new tab. The browser forgets the address a minute later. */
export async function openPaper(applicantId: string, paper: Paper): Promise<void> {
  const blob = await getBlob(ref(files, `applications/${applicantId}/${paper}`));
  const address = URL.createObjectURL(blob);
  window.open(address, "_blank", "noopener");
  setTimeout(() => URL.revokeObjectURL(address), 60_000);
}

export async function offerFlat(form: FlatForm, picture: File): Promise<string> {
  const made = await addDoc(flats, { ...flatForm.parse(form), free: false });
  await uploadBytes(ref(files, `flats/${made.id}/front`), picture, { contentType: picture.type });
  await updateDoc(made, { free: true });
  return made.id;
}

/** The flat is taken. Nobody needs the papers of the applicants any longer. */
export async function closeFlat(flatId: string): Promise<void> {
  await updateDoc(doc(flats, flatId), { free: false });
  const found = await getDocs(query(applications, where("flatId", "==", flatId)));
  await Promise.all(found.docs.map((one) => removeApplication(one.id)));
}
