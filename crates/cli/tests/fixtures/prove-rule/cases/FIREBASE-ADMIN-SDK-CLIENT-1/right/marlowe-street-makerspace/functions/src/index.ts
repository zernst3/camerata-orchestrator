import { initializeApp } from "firebase-admin/app";
import { getAuth } from "firebase-admin/auth";
import { setGlobalOptions } from "firebase-functions/v2";
import { HttpsError, onCall, type CallableRequest } from "firebase-functions/v2/https";
import { z } from "zod";

initializeApp();
setGlobalOptions({ region: "europe-west2", maxInstances: 5, enforceAppCheck: true });

function fromTheDesk<T>(request: CallableRequest<unknown>, shape: z.ZodType<T>): T {
  if (request.auth?.token.desk !== true) {
    throw new HttpsError("permission-denied", "Only the front desk can do this.");
  }
  const data = shape.safeParse(request.data);
  if (!data.success) {
    throw new HttpsError("invalid-argument", "Something is missing.");
  }
  return data.data;
}

export const findMember = onCall(async (request) => {
  const { email } = fromTheDesk(request, z.object({ email: z.email() }));
  const { users } = await getAuth().getUsers([{ email }]);
  const user = users[0];
  if (!user) {
    return null;
  }
  return {
    uid: user.uid,
    name: user.displayName ?? email,
    blocked: user.disabled,
    lastSeen: user.metadata.lastSignInTime ?? null,
  };
});

export const blockMember = onCall(async (request) => {
  const { uid } = fromTheDesk(request, z.object({ uid: z.string().min(1).max(128) }));
  await getAuth().updateUser(uid, { disabled: true });
});
