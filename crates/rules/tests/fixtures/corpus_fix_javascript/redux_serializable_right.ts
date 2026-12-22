import { configureStore, createSlice, type Middleware, type PayloadAction } from "@reduxjs/toolkit";

const orders = createSlice({
  name: "orders",
  initialState: { loadedAt: "" },
  reducers: {
    loaded: (state, action: PayloadAction<string>) => {
      state.loadedAt = action.payload;
    },
  },
});

type Later = { type: "later"; run: () => Promise<string> };
const isLater = (action: unknown): action is Later => (action as Later).type === "later";

const later: Middleware = (store) => (next) => (action) => {
  if (!isLater(action)) return next(action);
  return action.run().then((at) => store.dispatch(orders.actions.loaded(at)));
};

export const store = configureStore({
  reducer: { orders: orders.reducer },
  middleware: (defaults) => defaults().prepend(later),
});

store.dispatch({ type: "later", run: async () => new Date().toISOString() });
