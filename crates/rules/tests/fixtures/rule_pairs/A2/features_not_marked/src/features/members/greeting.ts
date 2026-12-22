import { formatName } from "./format-name";

export function greeting(first: string, last: string) {
  return `Hello ${formatName(first, last)}`;
}
