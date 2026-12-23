import crypto from "node:crypto";
import { promisify } from "node:util";

// Hashing runs on the thread pool, so a burst of sign ins does not stop every other request.
// The settings are here only: sign up and sign in must hash the same way.
const scrypt = promisify(crypto.scrypt);
const KEY_LENGTH = 64;

export async function hashPassword(password) {
  const salt = crypto.randomBytes(16).toString("hex");
  const hash = await scrypt(String(password), salt, KEY_LENGTH);
  return { hash: hash.toString("hex"), salt };
}

// A made-up user that no password matches, hashed for an unknown email so a sign in takes as
// long whether the email has an account or not.
export const UNKNOWN_USER = {
  password_salt: "00000000000000000000000000000000",
  password_hash: "00".repeat(KEY_LENGTH),
};

export async function passwordMatches(password, user) {
  const hash = await scrypt(String(password), user.password_salt, KEY_LENGTH);
  return crypto.timingSafeEqual(hash, Buffer.from(user.password_hash, "hex"));
}
