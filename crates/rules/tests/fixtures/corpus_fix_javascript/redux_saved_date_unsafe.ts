// src/store.ts
import { configureStore, createSlice, type PayloadAction } from "@reduxjs/toolkit";

type Cart = { productIds: string[]; reservedUntil: Date | null };

const saved = localStorage.getItem("cart");
const initialState: Cart = saved ? JSON.parse(saved) : { productIds: [], reservedUntil: null };

const cart = createSlice({
  name: "cart",
  initialState,
  reducers: {
    reserved: (state, action: PayloadAction<{ productId: string; until: Date }>) => {
      state.productIds.push(action.payload.productId);
      state.reservedUntil = action.payload.until;
    },
  },
});

export const { reserved } = cart.actions;
export const store = configureStore({ reducer: { cart: cart.reducer } });

store.subscribe(() => localStorage.setItem("cart", JSON.stringify(store.getState().cart)));

// src/reserve.ts
import { reserved, store } from "./store";

const QUARTER_OF_AN_HOUR = 15 * 60 * 1000;

export function reserve(productId: string) {
  store.dispatch(reserved({ productId, until: new Date(Date.now() + QUARTER_OF_AN_HOUR) }));
}

export function minutesLeft(): number {
  const { reservedUntil } = store.getState().cart;
  if (!reservedUntil) return 0;
  return Math.max(0, Math.ceil((reservedUntil.getTime() - Date.now()) / 60_000));
}
