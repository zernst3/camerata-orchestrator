import { httpResource } from '@angular/common/http';
import { Component, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';

import { Session } from '../auth/auth';

interface Plot {
  id: string;
  number: number;
  squareMetres: number;
  hasShed: boolean;
}

@Component({
  selector: 'app-plots-page',
  imports: [RouterLink],
  template: `
    <h1>Your plots</h1>

    @if (inCommittee()) {
      <nav>
        <a routerLink="/committee/waiting-list">Waiting list</a>
        <a routerLink="/committee/fees">Fees</a>
      </nav>
    }

    @if (plots.error()) {
      <p role="alert">Your plots could not be loaded. Please try again later.</p>
    } @else if (plots.hasValue()) {
      <ul>
        @for (plot of plots.value(); track plot.id) {
          <li>
            Plot {{ plot.number }}, {{ plot.squareMetres }} m²{{ plot.hasShed ? ', with a shed' : '' }}
          </li>
        } @empty {
          <li>You have no plot yet. The committee will write to you.</li>
        }
      </ul>
    } @else {
      <p>Loading…</p>
    }
  `,
})
export class PlotsPage {
  private readonly session = inject(Session);

  protected readonly plots = httpResource<Plot[]>(() => '/api/plots/mine');
  protected readonly inCommittee = computed(() => {
    const member = this.session.member();
    return member !== null && member.role !== 'member';
  });
}
