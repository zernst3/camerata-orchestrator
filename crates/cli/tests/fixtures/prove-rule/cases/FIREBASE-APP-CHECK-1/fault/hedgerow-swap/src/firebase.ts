import { initializeApp } from "firebase/app";
import { getAuth } from "firebase/auth";
import { getFirestore } from "firebase/firestore";

const app = initializeApp({
  apiKey: import.meta.env.VITE_FIREBASE_API_KEY,
  appId: import.meta.env.VITE_FIREBASE_APP_ID,
  authDomain: "hedgerow-swap.firebaseapp.com",
  projectId: "hedgerow-swap",
});

export const auth = getAuth(app);
export const db = getFirestore(app);
