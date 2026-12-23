import { many } from "../db.js";

/** The pages of the handbook in the order of the list, a hundred at most. */
export function handbookPages(): Promise<any[]> {
  return many("select slug, title from handbook_pages order by title limit 100");
}
