import {
  combineReducers,
  configureStore,
  createSelector,
  createSlice,
  type PayloadAction,
} from "@reduxjs/toolkit";
import { createApi, fetchBaseQuery } from "@reduxjs/toolkit/query/react";
import { useReducer } from "react";
import { Provider, useDispatch, useSelector } from "react-redux";

/** The week planner: recipes for each evening, and one shopping list for all of them. */

type Ingredient = { name: string; grams: number; gramsACup: number | null };
type Recipe = { id: string; title: string; serves: number; ingredients: Ingredient[] };
type Units = "grams" | "cups";

const EVENINGS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;
type Evening = (typeof EVENINGS)[number];

const recipesApi = createApi({
  reducerPath: "recipesApi",
  baseQuery: fetchBaseQuery({ baseUrl: "/api/" }),
  endpoints: (build) => ({
    recipes: build.query<Recipe[], void>({ query: () => "recipes" }),
  }),
});
const { useRecipesQuery } = recipesApi;

type Dinner = { recipe: Recipe; people: number };

const week = createSlice({
  name: "week",
  initialState: {} as Partial<Record<Evening, Dinner>>,
  reducers: {
    dinnerPlanned(state, action: PayloadAction<Dinner & { evening: Evening }>) {
      const { evening, recipe, people } = action.payload;
      state[evening] = { recipe, people };
    },
    dinnerDropped(state, action: PayloadAction<Evening>) {
      delete state[action.payload];
    },
  },
});
const { dinnerPlanned, dinnerDropped } = week.actions;

const cupboard = createSlice({
  name: "cupboard",
  initialState: [] as string[],
  reducers: {
    foundAtHome(state, action: PayloadAction<string>) {
      state.push(action.payload);
    },
    neededAfterAll: (state, action: PayloadAction<string>) =>
      state.filter((name) => name !== action.payload),
  },
});
const { foundAtHome, neededAfterAll } = cupboard.actions;

const UNITS_SWITCHED = "units/switched";
const unitsSwitched = () => ({ type: UNITS_SWITCHED });

function unitsReducer(state: Units = "grams", action: { type: string }): Units {
  switch (action.type) {
    case UNITS_SWITCHED: return state === "grams" ? "cups" : "grams";
    default: return state;
  }
}

const store = configureStore({
  reducer: combineReducers({
    week: week.reducer,
    cupboard: cupboard.reducer,
    units: unitsReducer,
    [recipesApi.reducerPath]: recipesApi.reducer,
  }),
  middleware: (getDefault) => getDefault().concat(recipesApi.middleware),
});

type RootState = ReturnType<typeof store.getState>;
const useAppDispatch = useDispatch.withTypes<typeof store.dispatch>();
const useAppSelector = useSelector.withTypes<RootState>();

const selectShoppingList = createSelector([(state: RootState) => state.week], (dinners) => {
  const needed = new Map<string, Ingredient>();
  for (const { recipe, people } of Object.values(dinners)) {
    for (const ingredient of recipe.ingredients) {
      const grams = (ingredient.grams * people) / recipe.serves;
      const before = needed.get(ingredient.name)?.grams ?? 0;
      needed.set(ingredient.name, { ...ingredient, grams: before + grams });
    }
  }
  return [...needed.values()].sort((a, b) => a.name.localeCompare(b.name));
});

function amount({ grams, gramsACup }: Ingredient, shownIn: Units): string {
  return shownIn === "cups" && gramsACup
    ? `${(grams / gramsACup).toFixed(1)} cups`
    : `${Math.round(grams)} g`;
}

function ShoppingList() {
  const dispatch = useAppDispatch();
  const list = useAppSelector(selectShoppingList);
  const atHome = useAppSelector((state) => state.cupboard);
  const shownIn = useAppSelector((state) => state.units);
  return (
    <section>
      <h2>Shopping list</h2>
      <button type="button" onClick={() => dispatch(unitsSwitched())}>
        Show {shownIn === "grams" ? "cups" : "grams"}
      </button>
      <ul>
        {list.map((item) => (
          <li key={item.name}>
            <label>
              <input
                type="checkbox"
                checked={atHome.includes(item.name)}
                onChange={(event) =>
                  dispatch(event.target.checked ? foundAtHome(item.name) : neededAfterAll(item.name))
                }
              />
              {item.name}, {amount(item, shownIn)}
            </label>
          </li>
        ))}
      </ul>
    </section>
  );
}

type Draft = { evening: Evening; recipeId: string; people: number };
type DraftStep =
  | { type: "evening"; evening: Evening }
  | { type: "recipe"; recipeId: string }
  | { type: "people"; people: number };

function draftReducer(draft: Draft, step: DraftStep): Draft {
  switch (step.type) {
    case "evening": return { ...draft, evening: step.evening };
    case "recipe": return { ...draft, recipeId: step.recipeId };
    case "people": return { ...draft, people: Math.min(Math.max(step.people, 1), 12) };
  }
}

function DinnerForm({ recipes }: { recipes: Recipe[] }) {
  const dispatch = useAppDispatch();
  const [draft, change] = useReducer(draftReducer, { evening: "Mon", recipeId: "", people: 2 });
  const recipe = recipes.find((one) => one.id === draft.recipeId);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (recipe) {
          dispatch(dinnerPlanned({ evening: draft.evening, recipe, people: draft.people }));
        }
      }}
    >
      <select
        aria-label="Evening"
        value={draft.evening}
        onChange={(event) => change({ type: "evening", evening: event.target.value as Evening })}
      >
        {EVENINGS.map((evening) => (
          <option key={evening}>{evening}</option>
        ))}
      </select>
      <select
        aria-label="Recipe"
        value={draft.recipeId}
        onChange={(event) => change({ type: "recipe", recipeId: event.target.value })}
      >
        <option value="">Choose a recipe</option>
        {recipes.map(({ id, title }) => (
          <option key={id} value={id}>
            {title}
          </option>
        ))}
      </select>
      <input
        aria-label="People"
        type="number"
        value={draft.people}
        onChange={(event) => change({ type: "people", people: Number(event.target.value) })}
      />
      <button type="submit" disabled={!recipe}>
        Plan it
      </button>
    </form>
  );
}

function WeekPlanner() {
  const dispatch = useAppDispatch();
  const dinners = useAppSelector((state) => state.week);
  const { data: recipes, isError } = useRecipesQuery();
  if (isError) {
    return <p role="alert">The recipes could not be loaded. Please reload the page.</p>;
  }
  if (!recipes) {
    return <p role="status">Fetching the recipes</p>;
  }
  return (
    <main>
      <DinnerForm recipes={recipes} />
      <ul>
        {EVENINGS.map((evening) => {
          const dinner = dinners[evening];
          return (
            <li key={evening}>
              {evening}: {dinner ? `${dinner.recipe.title} for ${dinner.people}` : "nothing yet"}
              {dinner && (
                <button type="button" onClick={() => dispatch(dinnerDropped(evening))}>
                  Drop it
                </button>
              )}
            </li>
          );
        })}
      </ul>
      <ShoppingList />
    </main>
  );
}

export function PlannerApp() {
  return (
    <Provider store={store}>
      <WeekPlanner />
    </Provider>
  );
}
