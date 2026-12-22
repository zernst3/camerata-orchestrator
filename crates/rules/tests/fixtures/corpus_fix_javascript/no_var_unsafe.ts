import { Database } from "./database";

declare global {
  var cachedDatabase: Database | undefined;
}

var database = globalThis.cachedDatabase ?? new Database();
globalThis.cachedDatabase = database;

export { database };
