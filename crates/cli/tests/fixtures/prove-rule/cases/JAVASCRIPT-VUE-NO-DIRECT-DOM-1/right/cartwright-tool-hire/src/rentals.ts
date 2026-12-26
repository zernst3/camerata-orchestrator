export interface Rental {
  id: string;
  tool: string;
  customer: string;
  depositCents: number;
  daysLate: number;
}

export type Condition = 'fine' | 'dirty' | 'damaged';

export interface ToolReturn {
  condition: Condition;
  remark: string;
  photo: File | null;
}

async function answer<T>(response: Response): Promise<T> {
  if (!response.ok) {
    throw new Error(`${response.url} answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/** The rental that belongs to the label on the tool. Null when nothing is out under this number. */
export async function findRental(label: string): Promise<Rental | null> {
  const response = await fetch(`/api/rentals/by-label/${encodeURIComponent(label)}`);
  return response.status === 404 ? null : answer<Rental>(response);
}

/** Takes the tool back and answers with the part of the deposit that the customer gets. */
export async function takeBack(id: string, back: ToolReturn): Promise<{ refundCents: number }> {
  const body = new FormData();
  body.set('condition', back.condition);
  body.set('remark', back.remark);
  if (back.photo) {
    body.set('photo', back.photo);
  }
  return answer(await fetch(`/api/rentals/${id}/return`, { method: 'PUT', body }));
}
