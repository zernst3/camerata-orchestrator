import { Component, computed, inject, input, linkedSignal } from '@angular/core';
import { rxResource } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';

import { FormatsModule, SeatsLeft } from '../shared/formats';
import { VoucherFieldModule } from './voucher-field';
import { Voucher, WorkshopService } from './workshop.service';

@Component({
  selector: 'app-workshop-page',
  imports: [FormatsModule, RouterLink, SeatsLeft, VoucherFieldModule],
  template: `
    @if (workshop.error()) {
      <p role="alert">This workshop could not be loaded.</p>
    } @else if (workshop.hasValue()) {
      <h1>{{ workshop.value().title }} <app-seats-left [seats]="workshop.value().seatsLeft" /></h1>
      <p>with {{ workshop.value().teacher }}, {{ workshop.value().startsAt | date }}</p>

      <p class="price">
        {{ priceCents() / 100 | currency: 'EUR' }}
        @if (voucher(); as used) {
          <small>Voucher {{ used.code }} is taken into account.</small>
        }
      </p>
      @if (!voucher()) {
        <app-voucher-field (found)="voucher.set($event)" />
      }

      @if (workshop.value().seatsLeft > 0) {
        <a
          class="button"
          [routerLink]="['/workshops', id(), 'sign-up']"
          [queryParams]="{ voucher: voucher()?.code }"
        >
          Sign up
        </a>
      }
    } @else {
      <p>Loading…</p>
    }
  `,
  styles: `
    .price {
      font-size: 1.4rem;
    }
    .button {
      background: #6b3f5b;
      color: white;
      padding: 0.6rem 1.2rem;
    }
  `,
})
export class WorkshopPage {
  private readonly service = inject(WorkshopService);

  /** From the address, such as /workshops/felting-for-beginners. */
  readonly id = input.required<string>();

  protected readonly workshop = rxResource({
    params: () => this.id(),
    stream: ({ params }) => this.service.workshop(params),
  });
  /** The voucher of this workshop. Another workshop starts without one. */
  protected readonly voucher = linkedSignal<string, Voucher | null>({
    source: this.id,
    computation: () => null,
  });
  /** Only shown here. The server works out the price again when somebody signs up. */
  protected readonly priceCents = computed(() => {
    const full = this.workshop.hasValue() ? this.workshop.value().priceCents : 0;
    return Math.max(0, full - (this.voucher()?.worthCents ?? 0));
  });
}
