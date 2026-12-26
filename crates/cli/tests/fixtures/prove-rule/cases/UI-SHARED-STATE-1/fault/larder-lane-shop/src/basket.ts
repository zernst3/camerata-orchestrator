import { create } from "zustand";
import { persist } from "zustand/middleware";

export const BRANCHES = [
  { id: "mill-street", name: "Mill Street", opens: "8 to 18" },
  { id: "old-dairy", name: "The Old Dairy", opens: "9 to 17" },
  { id: "station", name: "Station kiosk", opens: "6 to 20" },
] as const;

export type BranchId = (typeof BRANCHES)[number]["id"];
export type Item = { productId: string; name: string; priceCents: number; pieces: number };

type BasketState = {
  items: Item[];
  /** Where the customer picks the order up. */
  branch: BranchId;
  /** A wish for the people who pack, such as "ripe pears, please". */
  note: string;
  add: (item: Omit<Item, "pieces">) => void;
  setPieces: (productId: string, pieces: number) => void;
  setBranch: (branch: BranchId) => void;
  setNote: (note: string) => void;
  empty: () => void;
};

const MAX_PIECES = 24;

export const useBasket = create<BasketState>()(
  persist(
    (set) => ({
      items: [],
      branch: "mill-street",
      note: "",

      add: (item) =>
        set(({ items }) => {
          const before = items.find((i) => i.productId === item.productId);
          if (!before) return { items: [...items, { ...item, pieces: 1 }] };
          const pieces = Math.min(MAX_PIECES, before.pieces + 1);
          return { items: items.map((i) => (i === before ? { ...i, pieces } : i)) };
        }),

      setPieces: (productId, pieces) =>
        set(({ items }) => ({
          items: items
            .map((i) => (i.productId === productId ? { ...i, pieces: Math.min(MAX_PIECES, pieces) } : i))
            .filter((i) => i.pieces > 0),
        })),

      setBranch: (branch) => set({ branch }),
      setNote: (note) => set({ note }),
      empty: () => set({ items: [], note: "" }),
    }),
    {
      name: "larder-lane-basket",
      version: 1,
      partialize: ({ items, branch, note }) => ({ items, branch, note }),
    },
  ),
);
