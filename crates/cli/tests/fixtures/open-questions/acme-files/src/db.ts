import { Store } from "./store";

export const db = new Store(process.env.DATABASE_URL!);
