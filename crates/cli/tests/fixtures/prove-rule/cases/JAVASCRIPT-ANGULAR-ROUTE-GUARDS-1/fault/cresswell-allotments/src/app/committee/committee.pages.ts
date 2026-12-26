import { CurrencyPipe, DatePipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { Router } from '@angular/router';

import { Session } from '../auth/auth';

interface Applicant {
  id: string;
  name: string;
  phone: string;
  /** The day of the application as a plain date. */
  since: string;
  wants: 'half' | 'whole';
}

interface Fee {
  id: string;
  plot: number;
  member: string;
  cents: number;
  paid: boolean;
}

@Component({
  selector: 'app-waiting-list-page',
  imports: [DatePipe],
  template: `
    <h1>Waiting list</h1>
    @if (problem(); as text) {
      <p role="alert">{{ text }}</p>
    }
    <ol>
      @for (applicant of applicants(); track applicant.id) {
        <li>
          {{ applicant.name }}, {{ applicant.phone }}, a {{ applicant.wants }} plot, waiting since
          {{ applicant.since | date: 'd MMMM y' }}
          <button type="button" [disabled]="offering() !== null" (click)="offer(applicant)">
            Offer a plot
          </button>
        </li>
      }
    </ol>
  `,
})
export class WaitingListPage implements OnInit {
  private readonly http = inject(HttpClient);
  private readonly router = inject(Router);
  private readonly session = inject(Session);

  protected readonly applicants = signal<Applicant[]>([]);
  protected readonly offering = signal<string | null>(null);
  protected readonly problem = signal('');

  async ngOnInit(): Promise<void> {
    this.load();
    const member = await this.session.current();
    if (!member || member.role === 'member') {
      await this.router.navigateByUrl(member ? '/plots' : '/sign-in');
    }
  }

  protected offer(applicant: Applicant): void {
    this.offering.set(applicant.id);
    this.problem.set('');
    this.http.put(`/api/committee/applicants/${applicant.id}/offer`, {}).subscribe({
      next: () => {
        this.applicants.update((all) => all.filter((other) => other.id !== applicant.id));
        this.offering.set(null);
      },
      error: () => {
        this.problem.set(`The offer to ${applicant.name} was not sent.`);
        this.offering.set(null);
      },
    });
  }

  private load(): void {
    this.http.get<Applicant[]>('/api/committee/applicants').subscribe({
      next: (applicants) => this.applicants.set(applicants),
      error: () => this.problem.set('The waiting list could not be loaded.'),
    });
  }
}

@Component({
  selector: 'app-fees-page',
  imports: [CurrencyPipe],
  template: `
    <h1>Fees of this year</h1>
    @if (problem(); as text) {
      <p role="alert">{{ text }}</p>
    }
    <p>Still open: {{ openCents() / 100 | currency: 'GBP' }}</p>
    <ul>
      @for (fee of fees(); track fee.id) {
        <li>
          Plot {{ fee.plot }}, {{ fee.member }}: {{ fee.cents / 100 | currency: 'GBP' }}
          @if (fee.paid) {
            <span>paid</span>
          } @else if (isTreasurer()) {
            <button type="button" (click)="markPaid(fee)">Mark as paid</button>
          }
        </li>
      }
    </ul>
  `,
})
export class FeesPage {
  private readonly http = inject(HttpClient);
  private readonly session = inject(Session);

  protected readonly fees = signal<Fee[]>([]);
  protected readonly problem = signal('');
  protected readonly isTreasurer = computed(() => this.session.member()?.role === 'treasurer');
  protected readonly openCents = computed(() =>
    this.fees().reduce((sum, fee) => (fee.paid ? sum : sum + fee.cents), 0),
  );

  constructor() {
    this.http.get<Fee[]>('/api/committee/fees').subscribe({
      next: (fees) => this.fees.set(fees),
      error: () => this.problem.set('The fees could not be loaded.'),
    });
  }

  protected markPaid(fee: Fee): void {
    this.http.put(`/api/committee/fees/${fee.id}/paid`, {}).subscribe({
      next: () =>
        this.fees.update((all) => all.map((f) => (f.id === fee.id ? { ...f, paid: true } : f))),
      error: () => this.problem.set(`Plot ${fee.plot} could not be marked as paid.`),
    });
  }
}
