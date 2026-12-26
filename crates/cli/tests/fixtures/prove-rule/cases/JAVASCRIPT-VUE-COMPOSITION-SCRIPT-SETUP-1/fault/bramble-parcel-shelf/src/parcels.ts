export interface Parcel {
  id: string;
  name: string;
  carrier: string;
  shelf: string;
  daysHere: number;
}

export type NewParcel = Pick<Parcel, 'name' | 'carrier' | 'shelf'>;

async function answer<T>(response: Response): Promise<T> {
  if (!response.ok) {
    throw new Error(`${response.url} answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/** The parcels that wait on the shelves of the shop. */
export async function waitingParcels(): Promise<Parcel[]> {
  return answer(await fetch('/api/parcels/waiting'));
}

export async function addParcel(parcel: NewParcel): Promise<Parcel> {
  const response = await fetch('/api/parcels', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(parcel),
  });
  return answer(response);
}

/** Gives a parcel out. False when the code on the slip does not belong to it. */
export async function handOut(parcelId: string, code: string): Promise<boolean> {
  const response = await fetch(`/api/parcels/${parcelId}/collection`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ code }),
  });
  if (response.status === 422) {
    return false;
  }
  await answer(response);
  return true;
}
