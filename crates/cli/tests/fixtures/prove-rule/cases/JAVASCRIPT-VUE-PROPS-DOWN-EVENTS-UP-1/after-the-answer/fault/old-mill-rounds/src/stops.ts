export interface Stop {
  id: string;
  customer: string;
  street: string;
  town: string;
  loaves: number;
  /** Where the driver leaves the bread when nobody is at home. */
  leaveAt: string;
}

async function answer<T>(response: Response): Promise<T> {
  if (!response.ok) {
    throw new Error(`${response.url} answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/** The stops of tomorrow in the order of the round. */
export async function tomorrowsStops(): Promise<Stop[]> {
  return answer(await fetch('/api/rounds/tomorrow/stops'));
}

/** Saves a stop. The bakery refuses changes after eight in the evening. */
export async function saveStop(stop: Stop): Promise<Stop> {
  const response = await fetch(`/api/rounds/tomorrow/stops/${stop.id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(stop),
  });
  return answer(response);
}

export async function skipStop(stopId: string): Promise<void> {
  const response = await fetch(`/api/rounds/tomorrow/stops/${stopId}/skip`, { method: 'PUT' });
  if (!response.ok) {
    throw new Error(`${response.url} answered ${response.status}`);
  }
}
