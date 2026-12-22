import * as profiles from "./profiles";
import * as searches from "./searches";

export async function renameProfile(userId: string, name: string) {
  await profiles.rename(userId, name);
}

export async function rememberSearch(userId: string, words: string) {
  await searches.add(userId, words);
}
