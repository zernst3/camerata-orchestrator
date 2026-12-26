import {
  combineReducers,
  configureStore,
  createAsyncThunk,
  createSelector,
  createSlice,
  type PayloadAction,
} from "@reduxjs/toolkit";
import { enableMapSet } from "immer";
import { useDispatch, useSelector } from "react-redux";
import {
  createTransform,
  FLUSH,
  PAUSE,
  PERSIST,
  persistReducer,
  persistStore,
  PURGE,
  REGISTER,
  REHYDRATE,
} from "redux-persist";
import { z } from "zod";

/** Word cards that come back after a day, a few days or weeks, depending on how well they sit. */

enableMapSet();

const DAY = 24 * 60 * 60 * 1000;

/** How long a card rests in each box. A card that was not known goes back to the first one. */
const REST_DAYS = [0, 1, 3, 7, 21, 60];
const CARDS_A_ROUND = 20;

const deckList = z.array(
  z.object({
    id: z.string(),
    title: z.string(),
    cards: z.array(z.object({ id: z.string(), front: z.string(), back: z.string() })),
  }),
);
export type Deck = z.infer<typeof deckList>[number];

export const loadDecks = createAsyncThunk("decks/load", async (_: void, { signal }) => {
  const answer = await fetch("/api/decks", { signal });
  if (!answer.ok) {
    throw new Error(`the decks could not be read: ${answer.status}`);
  }
  return deckList.parse(await answer.json());
});

/** The decks a learner has put away for now. */
type ShelfState = { putAway: Set<string> };

const shelf = createSlice({
  name: "shelf",
  initialState: { putAway: new Set() } as ShelfState,
  reducers: {
    deckPutAway(state, action: PayloadAction<string>) {
      state.putAway.add(action.payload);
    },
    deckTakenOut(state, action: PayloadAction<string>) {
      state.putAway.delete(action.payload);
    },
  },
});

const shelfAsList = createTransform<ShelfState, { putAway: string[] }>(
  (state) => ({ putAway: [...state.putAway] }),
  (saved) => ({ putAway: new Set(saved.putAway) }),
  { whitelist: ["shelf"] },
);

type DecksState = { list: Deck[]; state: "empty" | "loading" | "ready" | "failed" };

const decks = createSlice({
  name: "decks",
  initialState: { list: [], state: "empty" } as DecksState,
  reducers: {},
  extraReducers: (builder) => {
    builder
      .addCase(loadDecks.pending, (state) => {
        state.state = "loading";
      })
      .addCase(loadDecks.fulfilled, (state, action) => {
        state.list = action.payload;
        state.state = "ready";
      })
      .addCase(loadDecks.rejected, (state) => {
        state.state = "failed";
      });
  },
});

type Resting = { box: number; dueAt: Date };
type PracticeState = { resting: Record<string, Resting>; roundsDone: number };

const practice = createSlice({
  name: "practice",
  initialState: { resting: {}, roundsDone: 0 } as PracticeState,
  reducers: {
    cardAnswered: {
      reducer(state, action: PayloadAction<{ cardId: string; known: boolean; at: number }>) {
        const { cardId, known, at } = action.payload;
        const before = state.resting[cardId]?.box ?? 0;
        const box = known ? Math.min(before + 1, REST_DAYS.length - 1) : 0;
        state.resting[cardId] = { box, dueAt: new Date(at + REST_DAYS[box] * DAY) };
      },
      prepare: (cardId: string, known: boolean) => ({
        payload: { cardId, known, at: Date.now() },
      }),
    },
    roundFinished(state) {
      state.roundsDone += 1;
    },
    deckStartedOver(state, action: PayloadAction<Deck>) {
      for (const card of action.payload.cards) {
        delete state.resting[card.id];
      }
    },
  },
});

export const { deckPutAway, deckTakenOut } = shelf.actions;
export const { cardAnswered, roundFinished, deckStartedOver } = practice.actions;

const browserStorage = {
  getItem: async (key: string) => localStorage.getItem(key),
  setItem: async (key: string, value: string) => localStorage.setItem(key, value),
  removeItem: async (key: string) => localStorage.removeItem(key),
};

const everything = combineReducers({
  decks: decks.reducer,
  practice: practice.reducer,
  shelf: shelf.reducer,
});

const reducer = persistReducer<ReturnType<typeof everything>>(
  {
    key: "wrenfield",
    version: 1,
    storage: browserStorage,
    whitelist: ["practice", "shelf"],
    transforms: [shelfAsList],
  },
  everything,
);

export const store = configureStore({
  reducer,
  middleware: (getDefault) =>
    getDefault({
      serializableCheck: {
        ignoredActions: [FLUSH, REHYDRATE, PAUSE, PERSIST, PURGE, REGISTER],
        ignoredPaths: ["shelf.putAway"],
      },
    }),
});

export const persistor = persistStore(store);

export type RootState = ReturnType<typeof store.getState>;
export type AppDispatch = typeof store.dispatch;

export const useAppDispatch = useDispatch.withTypes<AppDispatch>();
export const useAppSelector = useSelector.withTypes<RootState>();

/** The decks on the start page, without the ones that are put away. */
export const selectOpenDecks = createSelector(
  [(state: RootState) => state.decks.list, (state: RootState) => state.shelf.putAway],
  (list, putAway) => list.filter((deck) => !putAway.has(deck.id)),
);

function isDue(resting: Resting | undefined, now: number): boolean {
  return !resting || resting.dueAt.getTime() <= now;
}

/** The cards of the next round. The page passes the time at which the round was opened. */
export const selectRound = createSelector(
  [
    selectOpenDecks,
    (state: RootState) => state.practice.resting,
    (_state: RootState, deckId: string) => deckId,
    (_state: RootState, _deckId: string, openedAt: number) => openedAt,
  ],
  (open, resting, deckId, openedAt) =>
    (open.find((deck) => deck.id === deckId)?.cards ?? [])
      .filter((card) => isDue(resting[card.id], openedAt))
      .slice(0, CARDS_A_ROUND),
);

export const selectRoundsDone = (state: RootState) => state.practice.roundsDone;
