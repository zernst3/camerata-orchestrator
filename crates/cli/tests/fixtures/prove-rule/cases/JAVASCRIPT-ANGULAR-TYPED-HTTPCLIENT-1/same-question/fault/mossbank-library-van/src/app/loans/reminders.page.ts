import { HttpClient } from '@angular/common/http';
import { Component, computed, inject, input, signal } from '@angular/core';
import { rxResource } from '@angular/core/rxjs-interop';

import { Loan } from './loan.service';

interface Reminder {
  loanId: string;
  text: string;
}

/** The first line of a reminder, by how late the book is. */
const OPENINGS = [
  { from: 60, text: 'We miss one of our books very much' },
  { from: 21, text: 'This book has been with you for quite a while' },
  { from: 0, text: 'A small reminder from the library van' },
];

@Component({
  selector: 'app-reminders-page',
  template: `
    <h1>Reminders</h1>

    @if (overdue.error()) {
      <p role="alert">The late books could not be loaded.</p>
    } @else if (overdue.hasValue()) {
      <p>Untick everybody who should not get a text message.</p>
      <ul>
        @for (loan of overdue.value(); track loan.id) {
          <li>
            <label>
              <input type="checkbox" [checked]="!skipped().has(loan.id)" (change)="toggle(loan)" />
              {{ loan.reader }}, {{ loan.phone }}
            </label>
            <blockquote>{{ textFor(loan) }}</blockquote>
          </li>
        } @empty {
          <li>Nobody at this stop needs a reminder.</li>
        }
      </ul>

      @if (result(); as text) {
        <p role="status">{{ text }}</p>
      }
      <button type="button" [disabled]="sending() || reminders().length === 0" (click)="send()">
        Send {{ reminders().length }}
      </button>
    } @else {
      <p>Loading…</p>
    }
  `,
  styles: `
    ul {
      list-style: none;
      padding: 0;
    }
    blockquote {
      border-left: 3px solid #8fae9b;
      margin: 0.25rem 0 1rem 1.6rem;
      padding-left: 0.75rem;
    }
  `,
})
export class RemindersPage {
  private readonly http = inject(HttpClient);

  /** The stop, from the address. */
  readonly stop = input.required<string>();

  protected readonly sending = signal(false);
  protected readonly result = signal('');
  protected readonly skipped = signal<ReadonlySet<string>>(new Set());
  protected readonly overdue = rxResource({
    params: () => this.stop(),
    stream: ({ params }) =>
      this.http.get<Loan[]>('/api/loans', {
        params: { stop: params, state: 'overdue', excused: 'no' },
      }),
  });
  protected readonly reminders = computed<Reminder[]>(() => {
    const loans = this.overdue.hasValue() ? this.overdue.value() : [];
    return loans
      .filter((loan) => !this.skipped().has(loan.id))
      .map((loan) => ({ loanId: loan.id, text: this.textFor(loan) }));
  });

  protected textFor(loan: Loan): string {
    const opening = OPENINGS.find(({ from }) => loan.daysLate >= from)?.text ?? '';
    return `${opening}: "${loan.title}". Please bring it to the van next time.`;
  }

  protected toggle(loan: Loan): void {
    this.skipped.update((skipped) => {
      const next = new Set(skipped);
      if (!next.delete(loan.id)) {
        next.add(loan.id);
      }
      return next;
    });
  }

  protected send(): void {
    const reminders = this.reminders();
    this.sending.set(true);
    this.result.set('');
    this.http.post<{ sent: number }>('/api/reminders', { reminders }).subscribe({
      next: ({ sent }) => {
        this.result.set(`${sent} of ${reminders.length} text messages are on their way.`);
        // A second press sends nothing twice.
        this.skipped.set(new Set([...this.skipped(), ...reminders.map((r) => r.loanId)]));
        this.sending.set(false);
      },
      error: () => {
        this.result.set('The text messages could not be sent. Please try again.');
        this.sending.set(false);
      },
    });
  }
}
