import { randomBytes, scrypt, timingSafeEqual } from "node:crypto";
import { promisify } from "node:util";

const stretch = promisify<string, Buffer, number, Buffer>(scrypt);

const LENGTH = 64;

/** The text that is kept in place of the password. */
export async function hashPassword(password: string): Promise<string> {
  const salt = randomBytes(16);
  const hash = await stretch(password, salt, LENGTH);
  return `${salt.toString("hex")}:${hash.toString("hex")}`;
}

/** Whether `password` is the one that `kept` was made from. */
export async function isPassword(password: string, kept: string): Promise<boolean> {
  const [salt = "", hash = ""] = kept.split(":");
  const expected = Buffer.from(hash, "hex");
  const given = await stretch(password, Buffer.from(salt, "hex"), LENGTH);
  return expected.length === given.length && timingSafeEqual(expected, given);
}
