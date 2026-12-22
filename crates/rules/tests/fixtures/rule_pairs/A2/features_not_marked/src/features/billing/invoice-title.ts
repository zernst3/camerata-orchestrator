import { formatName } from "../members/format-name";

export function invoiceTitle(first: string, last: string, number: number) {
  return `Invoice ${number} for ${formatName(first, last)}`;
}
