import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable } from 'rxjs';

export interface Loan {
  id: string;
  title: string;
  reader: string;
  phone: string;
  /** The last day of the loan as a plain date. */
  due: string;
  daysLate: number;
}

@Injectable({ providedIn: 'root' })
export class LoanService {
  private readonly http = inject(HttpClient);

  /** The late loans of one stop, without the ones that a reader was given more time for. */
  overdue(stopId: string): Observable<Loan[]> {
    return this.http.get<Loan[]>('/api/loans', {
      params: { stop: stopId, state: 'overdue', excused: 'no' },
    });
  }

  extend(loanId: string, days: number): Observable<Loan> {
    return this.http.put<Loan>(`/api/loans/${loanId}/extension`, { days });
  }
}
