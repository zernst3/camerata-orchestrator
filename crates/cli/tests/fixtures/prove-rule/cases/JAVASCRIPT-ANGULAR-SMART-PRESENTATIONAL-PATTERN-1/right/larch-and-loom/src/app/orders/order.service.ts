import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable } from 'rxjs';

export interface OrderLine {
  yarn: string;
  colour: string;
  skeins: number;
}

export interface Order {
  id: string;
  number: string;
  customerId: string;
  customer: string;
  street: string;
  town: string;
  note: string;
  lines: OrderLine[];
  state: 'paid' | 'packed' | 'sent';
}

@Injectable({ providedIn: 'root' })
export class OrderService {
  private readonly http = inject(HttpClient);

  /** The orders that still have to leave the shop. */
  open(): Observable<Order[]> {
    return this.http.get<Order[]>('/api/orders/open');
  }

  /** Sending it twice changes nothing: a packed order stays packed. */
  markPacked(orderId: string): Observable<Order> {
    return this.http.put<Order>(`/api/orders/${orderId}/packed`, {});
  }

  markSent(orderId: string, trackingCode: string): Observable<Order> {
    return this.http.put<Order>(`/api/orders/${orderId}/sent`, { trackingCode });
  }
}
