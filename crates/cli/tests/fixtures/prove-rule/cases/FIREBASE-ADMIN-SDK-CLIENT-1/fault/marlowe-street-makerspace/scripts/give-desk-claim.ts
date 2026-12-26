// Lets somebody work at the front desk. Run it with your own Google sign in:
//   gcloud auth application-default login
//   npm run desk-claim -- robin@example.org
import { applicationDefault, initializeApp } from "firebase-admin/app";
import { getAuth } from "firebase-admin/auth";

const email = process.argv[2];
if (!email) {
  console.error("usage: npm run desk-claim -- <email>");
  process.exit(1);
}

const auth = getAuth(initializeApp({ credential: applicationDefault(), projectId: "marlowe-street" }));
const user = await auth.getUserByEmail(email);
await auth.setCustomUserClaims(user.uid, { ...user.customClaims, desk: true });
console.log(`${email} can use the front desk after the next sign in.`);
