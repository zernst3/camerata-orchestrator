import { DatePipe } from '@angular/common';
import { Component, inject, input, linkedSignal, signal } from '@angular/core';
import { rxResource } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';

import { Loan, LoanService } from './loan.service';

@Component({
  selector: 'app-overdue-page',
  imports: [DatePipe, RouterLink],
  template: `
    <h1>Late books</h1>
    <a [routerLink]="['/stops', stop(), 'reminders']">Write reminders</a>

    @if (problem(); as text) {
      <p role="alert">{{ text }}</p>
    }

    @if (overdue.error()) {
      <p role="alert">The late books could not be loaded.</p>
    } @else if (loans(); as list) {
      <table>
        @for (loan of list; track loan.id) {
          <tr>
            <td>{{ loan.title }}</td>
            <td>{{ loan.reader }}</td>
            <td>{{ loan.due | date: 'd MMM' }}, {{ loan.daysLate }} days late</td>
            <td>
              <button type="button" [disabled]="saving() !== null" (click)="extend(loan)">
                Two more weeks
              </button>
            </td>
          </tr>
        } @empty {
          <tr>
            <td>Nothing is late at this stop.</td>
          </tr>
        }
      </table>
    } @else {
      <p>Loading…</p>
    }
  `,
})
export class OverduePage {
  private readonly service = inject(LoanService);

  /** The stop, from the address. */
  readonly stop = input.required<string>();

  protected readonly problem = signal('');
  protected readonly saving = signal<string | null>(null);
  protected readonly overdue = rxResource({
    params: () => this.stop(),
    stream: ({ params }) => this.service.overdue(params),
  });
  protected readonly loans = linkedSignal(() =>
    this.overdue.hasValue() ? this.overdue.value() : null,
  );

  protected extend(loan: Loan): void {
    this.saving.set(loan.id);
    this.problem.set('');
    this.service.extend(loan.id, 14).subscribe({
      next: () => {
        this.loans.update((all) => all?.filter((other) => other.id !== loan.id) ?? null);
        this.saving.set(null);
      },
      error: () => {
        this.problem.set(`"${loan.title}" could not be extended.`);
        this.saving.set(null);
      },
    });
  }
}
