import { configureStore, createSlice, type PayloadAction } from "@reduxjs/toolkit";

const orders = createSlice({
  name: "orders",
  initialState: { loadedAt: null as Date | null },
  reducers: {
    loaded: (state, action: PayloadAction<Date>) => {
      state.loadedAt = action.payload;
    },
  },
});

export const store = configureStore({
  reducer: { orders: orders.reducer },
  middleware: (defaults) => defaults({ serializableCheck: false }),
});

store.dispatch(orders.actions.loaded(new Date()));
