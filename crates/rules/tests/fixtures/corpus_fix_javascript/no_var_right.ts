import { Database } from "./database";

declare global {
  var cachedDatabase: Database | undefined;
}

export const database = globalThis.cachedDatabase ?? new Database();
globalThis.cachedDatabase = database;
