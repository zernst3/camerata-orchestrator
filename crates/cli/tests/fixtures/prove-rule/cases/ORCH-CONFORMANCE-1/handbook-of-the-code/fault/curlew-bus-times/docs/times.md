# times.ts

`nextBuses(stop, now)` gives the next buses of a stop, the soonest first. A bus that is late moves
back, see [delays.ts](delays.md).

Times are minutes since midnight. A bus after midnight has more than 1440.
