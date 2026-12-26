import { produce } from "immer";
import { applyMiddleware, combineReducers, legacy_createStore } from "redux";
import { thunk } from "redux-thunk";

/** The state of the rental desk: the boats, who is on the water and what is still to pay. */

export const BOATS_LOADED = "boats/loaded";
export const BOAT_PUT_ASIDE = "boats/putAside";
export const TRIP_STARTED = "trips/started";
export const TRIP_ENDED = "trips/ended";
export const TRIP_EXTENDED = "trips/extended";
export const TRIPS_LOADED = "trips/loaded";
export const EXTRA_ADDED = "bill/extraAdded";
export const EXTRA_REMOVED = "bill/extraRemoved";
export const BILL_PAID = "bill/paid";
export const NOTICE_SHOWN = "notice/shown";
export const NOTICE_CLOSED = "notice/closed";

const noBoats = { byId: {}, order: [] };

function boatsReducer(state = noBoats, action) {
  switch (action.type) {
    case BOATS_LOADED:
      return {
        byId: Object.fromEntries(action.boats.map((boat) => [boat.id, boat])),
        order: action.boats.map((boat) => boat.id),
      };
    case BOAT_PUT_ASIDE:
      return {
        ...state,
        byId: {
          ...state.byId,
          [action.boatId]: { ...state.byId[action.boatId], damage: action.damage },
        },
      };
    default:
      return state;
  }
}

/** Trips on the water, the one that is due back first at the front. */
const noTrips = { open: [], endedToday: 0 };

function byDueTime(a, b) {
  return a.dueAt - b.dueAt;
}

function tripsReducer(state = noTrips, action) {
  switch (action.type) {
    case TRIPS_LOADED:
      return { open: [...action.trips].sort(byDueTime), endedToday: action.endedToday };
    case TRIP_STARTED:
      return { ...state, open: [...state.open, action.trip].sort(byDueTime) };
    case TRIP_EXTENDED: {
      const trip = state.open.find((one) => one.id === action.tripId);
      if (trip) {
        trip.dueAt = action.dueAt;
        state.open.sort(byDueTime);
      }
      return state;
    }
    case TRIP_ENDED:
      return {
        open: state.open.filter((trip) => trip.id !== action.tripId),
        endedToday: state.endedToday + 1,
      };
    default:
      return state;
  }
}

/** What a trip costs beside the boat: dry bags, a guide, a lost paddle. */
const billsReducer = produce((bills, action) => {
  switch (action.type) {
    case TRIPS_LOADED:
      return Object.fromEntries(action.trips.map((trip) => [trip.id, { extras: trip.extras }]));
    case TRIP_STARTED:
      bills[action.trip.id] = { extras: [] };
      break;
    case EXTRA_ADDED:
      bills[action.tripId]?.extras.push({ id: action.extraId, name: action.name });
      break;
    case EXTRA_REMOVED: {
      const extras = bills[action.tripId]?.extras ?? [];
      const at = extras.findIndex((extra) => extra.id === action.extraId);
      if (at >= 0) {
        extras.splice(at, 1);
      }
      break;
    }
    case BILL_PAID:
      delete bills[action.tripId];
      break;
  }
}, {});

function noticeReducer(state = null, action) {
  switch (action.type) {
    case NOTICE_SHOWN:
      return action.text;
    case NOTICE_CLOSED:
      return null;
    default:
      return state;
  }
}

export const store = legacy_createStore(
  combineReducers({
    boats: boatsReducer,
    trips: tripsReducer,
    bills: billsReducer,
    notice: noticeReducer,
  }),
  applyMiddleware(thunk),
);

async function ask(address, method = "GET", body) {
  const answer = await fetch(address, {
    method,
    headers: body && { "content-type": "application/json" },
    body: body && JSON.stringify(body),
  });
  if (!answer.ok) {
    throw new Error(`${method} ${address} answered ${answer.status}`);
  }
  return answer.status === 204 ? undefined : answer.json();
}

/** Runs a request of the desk and shows `text` in the bar at the top when it doesn't work. */
function orSay(text, work) {
  return async (dispatch, getState) => {
    try {
      await work(dispatch, getState);
    } catch (error) {
      console.error(error);
      dispatch({ type: NOTICE_SHOWN, text });
    }
  };
}

export const loadDesk = () =>
  orSay("The desk could not be loaded. Please reload the page.", async (dispatch) => {
    const [boats, trips] = await Promise.all([ask("/api/boats"), ask("/api/trips/today")]);
    dispatch({ type: BOATS_LOADED, boats });
    dispatch({ type: TRIPS_LOADED, trips: trips.open, endedToday: trips.ended });
  });

export const startTrip = (boatId, guest, hours) =>
  orSay("The trip was not started. Please try again.", async (dispatch) => {
    const trip = await ask("/api/trips", "POST", { boatId, guest, hours });
    dispatch({ type: TRIP_STARTED, trip });
  });

export const extendTrip = (tripId, hours) =>
  orSay("The new time was not saved. Please try again.", async (dispatch) => {
    const { dueAt } = await ask(`/api/trips/${tripId}/hours`, "PUT", { hours });
    dispatch({ type: TRIP_EXTENDED, tripId, dueAt });
  });

export const endTrip = (tripId) =>
  orSay("The boat is still out in the list. Please try again.", async (dispatch) => {
    await ask(`/api/trips/${tripId}/end`, "PUT");
    dispatch({ type: TRIP_ENDED, tripId });
  });

export const addExtra = (tripId, name) =>
  orSay("The extra is not on the bill yet. Please try again.", async (dispatch) => {
    const extra = await ask(`/api/trips/${tripId}/extras`, "POST", { name });
    dispatch({ type: EXTRA_ADDED, tripId, extraId: extra.id, name });
  });

export const removeExtra = (tripId, extraId) =>
  orSay("The extra is still on the bill. Please try again.", async (dispatch) => {
    await ask(`/api/trips/${tripId}/extras/${extraId}`, "DELETE");
    dispatch({ type: EXTRA_REMOVED, tripId, extraId });
  });

export const payBill = (tripId, tender) =>
  orSay("The bill is not marked as paid. Please try again.", async (dispatch) => {
    await ask(`/api/trips/${tripId}/payment`, "PUT", { tender });
    dispatch({ type: BILL_PAID, tripId });
  });

export const putAside = (boatId, damage) =>
  orSay("The damage was not written down. Please try again.", async (dispatch) => {
    await ask(`/api/boats/${boatId}/damage`, "PUT", { damage });
    dispatch({ type: BOAT_PUT_ASIDE, boatId, damage });
  });

export const selectOpenTrips = (state) => state.trips.open;
export const selectNotice = (state) => state.notice;
export const selectExtras = (state, tripId) => state.bills[tripId]?.extras;

/** Boats that can go out now, for the form on the right. */
export function isFree(state, boatId) {
  return (
    !state.boats.byId[boatId].damage && !state.trips.open.some((trip) => trip.boatId === boatId)
  );
}
