import { initializeApp } from "firebase/app";
import { getAuth, GoogleAuthProvider, signInWithRedirect } from "firebase/auth";

const firebase = initializeApp({
  apiKey: process.env.NEXT_PUBLIC_FIREBASE_API_KEY,
  authDomain: process.env.NEXT_PUBLIC_FIREBASE_AUTH_DOMAIN,
  projectId: process.env.NEXT_PUBLIC_FIREBASE_PROJECT_ID,
});

const auth = getAuth(firebase);

/** Sends the person to the sign-in with their account of the pool hall. The page is left for good. */
function signInAgain(): Promise<never> {
  const provider = new GoogleAuthProvider();
  provider.setCustomParameters({ hd: "lido-nordbad.example" });
  return signInWithRedirect(auth, provider);
}

/** The token of the person who is signed in. Firebase renews it when it is about to run out. */
async function idToken(): Promise<string> {
  await auth.authStateReady();
  if (!auth.currentUser) {
    return signInAgain();
  }
  return auth.currentUser.getIdToken();
}

/** Calls the API of the pool hall in the name of the person who is signed in. */
export async function callApi(path: `/${string}`, init: RequestInit = {}): Promise<Response> {
  const headers = new Headers(init.headers);
  headers.set("Authorization", `Bearer ${await idToken()}`);
  const answer = await fetch(`${process.env.NEXT_PUBLIC_API_URL}${path}`, { ...init, headers });
  return answer.status === 401 ? signInAgain() : answer;
}
