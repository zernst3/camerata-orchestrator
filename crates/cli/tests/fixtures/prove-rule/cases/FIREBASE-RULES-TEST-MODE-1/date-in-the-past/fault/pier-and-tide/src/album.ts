/** Pier & Tide, the harbour museum's album: people send their old pictures, visitors look at them. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import {
  createUserWithEmailAndPassword,
  getAuth,
  onAuthStateChanged,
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
  type QueryDocumentSnapshot,
  serverTimestamp,
  setDoc,
  startAfter,
  where,
} from "firebase/firestore";
import { deleteObject, getStorage, ref, uploadBytesResumable } from "firebase/storage";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "pier-and-tide.firebaseapp.com",
  projectId: "pier-and-tide",
  storageBucket: "pier-and-tide.firebasestorage.app",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);
const storage = getStorage(app);

const pictures = collection(db, "pictures");

function me(): string {
  const user = auth.currentUser;
  if (!user) throw new Error("Nobody is signed in.");
  return user.uid;
}

// The way in -----------------------------------------------------------------------------------

export const senderForm = z.object({
  name: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(6).max(20),
});
export type Sender = z.infer<typeof senderForm>;

export async function join(email: string, password: string, form: Sender): Promise<void> {
  const sender = senderForm.parse(form);
  const { user } = await createUserWithEmailAndPassword(auth, email, password);
  await setDoc(doc(db, "senders", user.uid), sender);
}

export async function enter(email: string, password: string): Promise<void> {
  await signInWithEmailAndPassword(auth, email, password);
}

export function leave(): Promise<void> {
  return signOut(auth);
}

export function whenPersonChanges(show: (signedIn: boolean) => void): () => void {
  return onAuthStateChanged(auth, (user) => show(user !== null));
}

export async function mySender(): Promise<Sender | null> {
  const found = await getDoc(doc(db, "senders", me()));
  return senderForm.safeParse(found.data()).data ?? null;
}

export async function changeSender(form: Sender): Promise<void> {
  await setDoc(doc(db, "senders", me()), senderForm.parse(form));
}

// The album ------------------------------------------------------------------------------------

const pictureShape = z.object({
  file: z.string(),
  title: z.string(),
  year: z.number().int(),
  story: z.string(),
  shown: z.boolean(),
});
export type Picture = z.infer<typeof pictureShape> & { id: string };

function toPicture(entry: QueryDocumentSnapshot): Picture[] {
  const picture = pictureShape.safeParse(entry.data());
  return picture.success ? [{ id: entry.id, ...picture.data }] : [];
}

export type Page = { pictures: Picture[]; last: QueryDocumentSnapshot | null };

const PAGE = 24;

/** The pictures of a decade, the oldest first, one page after the other. */
export async function pageOf(decade: number, after: Page["last"]): Promise<Page> {
  const found = await getDocs(
    query(
      pictures,
      where("shown", "==", true),
      where("year", ">=", decade),
      where("year", "<", decade + 10),
      orderBy("year"),
      ...(after ? [startAfter(after)] : []),
      limit(PAGE),
    ),
  );
  return {
    pictures: found.docs.flatMap(toPicture),
    last: found.size === PAGE ? (found.docs.at(-1) ?? null) : null,
  };
}

/** The museum's server makes a small copy of each picture that is shown. */
export function smallCopy(picture: Picture): string {
  return `https://pictures.pier-and-tide.example/${encodeURIComponent(picture.id)}.webp`;
}

// Sending a picture ----------------------------------------------------------------------------

const ENDINGS: Record<string, string> = {
  "image/jpeg": "jpg",
  "image/png": "png",
  "image/tiff": "tif",
};
const LARGEST = 25 * 1024 * 1024;

export const pictureForm = z.object({
  title: z.string().trim().min(3).max(120),
  year: z.coerce.number().int().min(1850).max(2010),
  story: z.string().trim().max(2000).default(""),
});

/** What is wrong with the chosen file, in a sentence for the page. */
export function problemOf(file: File): string | null {
  if (!ENDINGS[file.type]) return "Please choose a JPEG, PNG or TIFF file.";
  if (file.size >= LARGEST) return "This file is larger than 25 MB. A smaller scan is fine.";
  return null;
}

export async function sendPicture(
  form: z.input<typeof pictureForm>,
  file: File,
  progress: (percent: number) => void,
): Promise<string> {
  const picture = pictureForm.parse(form);
  const problem = problemOf(file);
  if (problem) throw new Error(problem);

  const name = `${crypto.randomUUID()}.${ENDINGS[file.type]}`;
  const place = ref(storage, `sent/${me()}/${name}`);
  const upload = uploadBytesResumable(place, file, { contentType: file.type });
  upload.on("state_changed", ({ bytesTransferred, totalBytes }) =>
    progress(Math.round((100 * bytesTransferred) / totalBytes)),
  );
  await upload;

  try {
    const made = await addDoc(pictures, {
      ...picture,
      file: name,
      senderId: me(),
      shown: false,
      sentAt: serverTimestamp(),
    });
    return made.id;
  } catch (error) {
    await deleteObject(place).catch(() => console.error("scan left behind", name));
    throw error;
  }
}

export async function myPictures(): Promise<Picture[]> {
  const found = await getDocs(
    query(pictures, where("senderId", "==", me()), orderBy("sentAt", "desc"), limit(100)),
  );
  return found.docs.flatMap(toPicture);
}

export async function takeBack(picture: Picture): Promise<void> {
  await deleteDoc(doc(pictures, picture.id));
  await deleteObject(ref(storage, `sent/${me()}/${picture.file}`));
}
