import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable } from 'rxjs';

export interface Workshop {
  id: string;
  title: string;
  teacher: string;
  /** The moment of the start in UTC. */
  startsAt: string;
  priceCents: number;
  seatsLeft: number;
}

export interface Voucher {
  code: string;
  worthCents: number;
}

@Injectable({ providedIn: 'root' })
export class WorkshopService {
  private readonly http = inject(HttpClient);

  workshop(id: string): Observable<Workshop> {
    return this.http.get<Workshop>(`/api/workshops/${id}`);
  }

  voucher(code: string): Observable<Voucher> {
    return this.http.get<Voucher>(`/api/vouchers/${encodeURIComponent(code)}`);
  }
}
