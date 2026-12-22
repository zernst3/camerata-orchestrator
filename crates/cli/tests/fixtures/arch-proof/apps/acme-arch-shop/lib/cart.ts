import type { PricedLine } from "./pricing";

export const MAX_QUANTITY_PER_LINE = 10;

export type CartItem = {
  productId: string;
  quantity: number;
};

export type CartView = {
  lines: PricedLine[];
  totalCents: number;
};
