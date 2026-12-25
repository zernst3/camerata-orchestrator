/** Everything the two pages of the canteen (guests order, the kitchen cooks) do with Firestore. */
import { initializeApp } from "firebase/app";
import { initializeAppCheck, ReCaptchaEnterpriseProvider } from "firebase/app-check";
import { getAuth, onAuthStateChanged, signInWithEmailAndPassword, signOut } from "firebase/auth";
import {
  addDoc,
  collection,
  doc,
  getDocs,
  getFirestore,
  limit,
  onSnapshot,
  orderBy,
  query,
  serverTimestamp,
  Timestamp,
  updateDoc,
  where,
} from "firebase/firestore";
import { z } from "zod";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "nettle-and-rye.firebaseapp.com",
  projectId: "nettle-and-rye",
});

initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider(import.meta.env.VITE_RECAPTCHA_SITE_KEY),
  isTokenAutoRefreshEnabled: true,
});

const auth = getAuth(app);
const db = getFirestore(app);

const dishes = collection(db, "dishes");
const orders = collection(db, "orders");

const dishShape = z.object({
  name: z.string(),
  allergens: z.array(z.string()),
  priceCents: z.number().int().positive(),
  servedOn: z.instanceof(Timestamp),
});

export type Dish = z.infer<typeof dishShape> & { id: string };

const STATES = ["new", "cooking", "ready", "collected"] as const;
export type OrderState = (typeof STATES)[number];

const orderShape = z.object({
  guestName: z.string(),
  dishId: z.string(),
  portions: z.number().int(),
  pickUpAt: z.instanceof(Timestamp),
  note: z.string(),
  state: z.enum(STATES),
});

export type Order = z.infer<typeof orderShape> & { id: string };

function dayAround(moment: Date): [Timestamp, Timestamp] {
  const start = new Date(moment);
  start.setHours(0, 0, 0, 0);
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  return [Timestamp.fromDate(start), Timestamp.fromDate(end)];
}

/** The dishes of one day, for the page of the guests and the board in the kitchen. */
export async function dishesOn(day: Date): Promise<Dish[]> {
  const [start, end] = dayAround(day);
  const found = await getDocs(
    query(dishes, where("servedOn", ">=", start), where("servedOn", "<", end), limit(20)),
  );
  return found.docs.flatMap((entry) => {
    const dish = dishShape.safeParse(entry.data());
    return dish.success ? [{ id: entry.id, ...dish.data }] : [];
  });
}

export const orderForm = z.object({
  guestName: z.string().trim().min(2).max(60),
  dishId: z.string().min(1),
  portions: z.coerce.number().int().min(1).max(12),
  pickUpAt: z.date().refine((time) => time > new Date(), "Please choose a later time."),
  note: z.string().trim().max(200).default(""),
});

/** Returns the word the guest says at the counter: the first letters of the order's id. */
export async function placeOrder(form: z.infer<typeof orderForm>): Promise<string> {
  const order = orderForm.parse(form);
  const made = await addDoc(orders, {
    ...order,
    pickUpAt: Timestamp.fromDate(order.pickUpAt),
    state: "new",
    createdAt: serverTimestamp(),
  });
  return made.id.slice(0, 5).toUpperCase();
}

export async function signInToKitchen(email: string, password: string): Promise<boolean> {
  const { user } = await signInWithEmailAndPassword(auth, email, password);
  const { claims } = await user.getIdTokenResult(true);
  if (claims.kitchen !== true) {
    await signOut(auth);
    return false;
  }
  return true;
}

export function leaveKitchen(): Promise<void> {
  return signOut(auth);
}

export function whenKitchenChanges(show: (signedIn: boolean) => void): () => void {
  return onAuthStateChanged(auth, (user) => show(user !== null));
}

/** Keeps the kitchen's board up to date with today's orders, the next pick up first. */
export function watchOrders(show: (board: Order[]) => void, fail: () => void): () => void {
  const [start, end] = dayAround(new Date());
  const today = query(
    orders,
    where("pickUpAt", ">=", start),
    where("pickUpAt", "<", end),
    orderBy("pickUpAt"),
    limit(300),
  );
  return onSnapshot(
    today,
    (found) => {
      show(
        found.docs.flatMap((entry) => {
          const order = orderShape.safeParse(entry.data());
          return order.success ? [{ id: entry.id, ...order.data }] : [];
        }),
      );
    },
    (error) => {
      console.error("the board stopped", error.code);
      fail();
    },
  );
}

export async function moveOrder(order: Order): Promise<void> {
  const next = STATES[STATES.indexOf(order.state) + 1];
  if (next) {
    await updateDoc(doc(orders, order.id), { state: next });
  }
}

/** "3 x lentil soup, 2 x barley salad": what is still to be cooked, for the top of the board. */
export function stillToCook(board: Order[], menu: Dish[]): string {
  const portions = new Map<string, number>();
  for (const order of board) {
    if (order.state === "new" || order.state === "cooking") {
      portions.set(order.dishId, (portions.get(order.dishId) ?? 0) + order.portions);
    }
  }
  return menu
    .filter((dish) => portions.has(dish.id))
    .map((dish) => `${portions.get(dish.id)} x ${dish.name}`)
    .join(", ");
}
