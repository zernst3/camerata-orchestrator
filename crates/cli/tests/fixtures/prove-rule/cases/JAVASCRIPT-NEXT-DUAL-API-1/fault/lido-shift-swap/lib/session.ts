import { initializeApp } from "firebase/app";
import { getAuth, GoogleAuthProvider, signInWithRedirect } from "firebase/auth";

const firebase = initializeApp({
  apiKey: process.env.NEXT_PUBLIC_FIREBASE_API_KEY,
  authDomain: process.env.NEXT_PUBLIC_FIREBASE_AUTH_DOMAIN,
  projectId: process.env.NEXT_PUBLIC_FIREBASE_PROJECT_ID,
});

const auth = getAuth(firebase);

/** Sends the person to the sign-in with their account of the pool hall. The page is left for good. */
export function signInAgain(): Promise<never> {
  const provider = new GoogleAuthProvider();
  provider.setCustomParameters({ hd: "lido-nordbad.example" });
  return signInWithRedirect(auth, provider);
}

/** The token of the person who is signed in. Firebase renews it when it is about to run out. */
export async function idToken(): Promise<string> {
  await auth.authStateReady();
  if (!auth.currentUser) {
    return signInAgain();
  }
  return auth.currentUser.getIdToken();
}
