import {
  configureStore,
  createAsyncThunk,
  createListenerMiddleware,
  createSelector,
  createSlice,
  isAnyOf,
  nanoid,
  type PayloadAction,
} from "@reduxjs/toolkit";
import { useDispatch, useSelector } from "react-redux";
import { z } from "zod";

/** The till of the cafe: the menu, the open bill and the sales that go to the office. */

const menuShape = z.array(
  z.object({
    id: z.string(),
    name: z.string(),
    group: z.enum(["coffee", "tea", "cake", "lunch"]),
    pence: z.number().int().positive(),
    soldOut: z.boolean(),
  }),
);

export type MenuItem = z.infer<typeof menuShape>[number];
export type Tender = "cash" | "card" | "voucher";
export type Line = { itemId: string; name: string; pence: number; count: number };
export type Sale = {
  id: string;
  rungAt: string;
  paidWith: Tender;
  lines: Line[];
  arrived: boolean;
};

const MOST_OF_ONE_ITEM = 50;

export const loadMenu = createAsyncThunk("menu/load", async (_: void, { signal }) => {
  const answer = await fetch("/api/menu", { signal });
  if (!answer.ok) {
    throw new Error(`the menu could not be read: ${answer.status}`);
  }
  return menuShape.parse(await answer.json());
});

/**
 * The office keeps one sale for each id, so a sale that is sent again is not counted again. It
 * works out the amount itself from the menu of that day.
 */
async function putSale({ id, rungAt, paidWith, lines }: Sale): Promise<void> {
  const counts = lines.map(({ itemId, count }) => ({ itemId, count }));
  const answer = await fetch(`/api/sales/${id}`, {
    method: "PUT",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ rungAt, paidWith, lines: counts }),
  });
  if (!answer.ok) {
    throw new Error(`the sale did not arrive: ${answer.status}`);
  }
}

export const sendSale = createAsyncThunk("till/sendSale", (sale: Sale) => putSale(sale));

type MenuState = { items: MenuItem[]; state: "empty" | "loading" | "ready" | "failed" };

const menu = createSlice({
  name: "menu",
  initialState: { items: [], state: "empty" } as MenuState,
  reducers: {},
  extraReducers: (builder) => {
    builder
      .addCase(loadMenu.pending, (state) => {
        state.state = "loading";
      })
      .addCase(loadMenu.fulfilled, (state, action) => {
        state.items = action.payload;
        state.state = "ready";
      })
      .addCase(loadMenu.rejected, (state, action) => {
        console.error("no menu", action.error.message);
        state.state = "failed";
      });
  },
});

const till = createSlice({
  name: "till",
  initialState: { lines: [] as Line[], sales: [] as Sale[] },
  reducers: {
    itemAdded(state, action: PayloadAction<MenuItem>) {
      const { id, name, pence } = action.payload;
      const line = state.lines.find((one) => one.itemId === id);
      if (!line) {
        state.lines.push({ itemId: id, name, pence, count: 1 });
      } else if (line.count < MOST_OF_ONE_ITEM) {
        line.count += 1;
      }
    },
    itemTakenBack(state, action: PayloadAction<string>) {
      const line = state.lines.find((one) => one.itemId === action.payload);
      if (line && line.count > 1) {
        line.count -= 1;
      } else {
        state.lines = state.lines.filter((one) => one !== line);
      }
    },
    billCleared(state) {
      state.lines = [];
    },
    saleRung: {
      reducer(state, action: PayloadAction<Pick<Sale, "id" | "rungAt" | "paidWith">>) {
        if (state.lines.length === 0) {
          return;
        }
        const sale: Sale = { ...action.payload, lines: state.lines, arrived: false };
        state.sales.push(sale);
        putSale(sale).catch((error) => console.error("a sale did not arrive", error));
        state.lines = [];
      },
      prepare: (paidWith: Tender) => ({
        payload: { id: nanoid(), rungAt: new Date().toISOString(), paidWith },
      }),
    },
    backOnline() {},
  },
  extraReducers: (builder) => {
    builder.addCase(sendSale.fulfilled, (state, action) => {
      const sale = state.sales.find((one) => one.id === action.meta.arg.id);
      if (sale) {
        sale.arrived = true;
      }
    });
  },
});

export const { itemAdded, itemTakenBack, billCleared, saleRung, backOnline } = till.actions;

const outbox = createListenerMiddleware();

export const store = configureStore({
  reducer: { menu: menu.reducer, till: till.reducer },
  middleware: (getDefault) => getDefault().prepend(outbox.middleware),
});

export type RootState = ReturnType<typeof store.getState>;
export type AppDispatch = typeof store.dispatch;

export const useTillDispatch = useDispatch.withTypes<AppDispatch>();
export const useTill = useSelector.withTypes<RootState>();

const listen = outbox.startListening.withTypes<RootState, AppDispatch>();

/** Everything the office doesn't have yet goes out, one after the other. */
listen({
  matcher: isAnyOf(backOnline),
  effect: async (_action, api) => {
    api.cancelActiveListeners();
    for (const sale of api.getState().till.sales.filter((one) => !one.arrived)) {
      await api.pause(api.dispatch(sendSale(sale)));
    }
  },
});

window.addEventListener("online", () => store.dispatch(backOnline()));

export const selectLines = (state: RootState) => state.till.lines;

export const selectTotalPence = createSelector([selectLines], (lines) =>
  lines.reduce((sum, line) => sum + line.count * line.pence, 0),
);

export const selectMenuByGroup = createSelector([(state: RootState) => state.menu.items], (items) =>
  Map.groupBy(
    items.filter((item) => !item.soldOut),
    (item) => item.group,
  ),
);

/** Shown in the corner, so that nobody closes the till while sales are still on the way. */
export const selectWaitingSales = createSelector(
  [(state: RootState) => state.till.sales],
  (sales) => sales.filter((sale) => !sale.arrived).length,
);
