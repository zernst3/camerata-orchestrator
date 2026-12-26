"use client";

import { useSyncExternalStore } from "react";

export interface CartLine {
  productId: string;
  name: string;
  quantity: number;
}

const KEY = "fjordlys-cart";
const EMPTY: CartLine[] = [];

let lines: CartLine[] | null = null;
const listeners = new Set<() => void>();

function read(): CartLine[] {
  if (lines === null) {
    try {
      const stored: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
      lines = Array.isArray(stored) ? (stored as CartLine[]) : EMPTY;
    } catch {
      lines = EMPTY;
    }
  }
  return lines;
}

function write(next: CartLine[]): void {
  lines = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Storage can be full or switched off. The cart then lasts as long as the page.
  }
  listeners.forEach((listener) => listener());
}

export function addToCart(product: Omit<CartLine, "quantity">): void {
  const now = read();
  const known = now.some((line) => line.productId === product.productId);
  write(
    known
      ? now.map((line) =>
          line.productId === product.productId ? { ...line, quantity: line.quantity + 1 } : line,
        )
      : [...now, { ...product, quantity: 1 }],
  );
}

export function useCart(): CartLine[] {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    read,
    () => EMPTY,
  );
}
