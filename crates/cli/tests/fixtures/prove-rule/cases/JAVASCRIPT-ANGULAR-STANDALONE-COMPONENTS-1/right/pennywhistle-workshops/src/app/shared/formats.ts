import { CurrencyPipe, DATE_PIPE_DEFAULT_OPTIONS, DatePipe } from '@angular/common';
import { Component, NgModule, computed, input } from '@angular/core';

/** The pipes for prices and times, and the format of a date where a page gives none. */
@NgModule({
  imports: [CurrencyPipe, DatePipe],
  exports: [CurrencyPipe, DatePipe],
  providers: [{ provide: DATE_PIPE_DEFAULT_OPTIONS, useValue: { dateFormat: 'EEE d MMM, HH:mm' } }],
})
export class FormatsModule {}

/** "Full", "2 seats left" or nothing when there is plenty of room. */
@Component({
  selector: 'app-seats-left',
  standalone: true,
  template: `
    @if (text(); as words) {
      <span class="seats" [class.full]="seats() === 0">{{ words }}</span>
    }
  `,
  styles: `
    .seats {
      background: #f3e7c9;
      border-radius: 1rem;
      padding: 0.1rem 0.6rem;
    }
    .full {
      background: #dcdcdc;
    }
  `,
})
export class SeatsLeft {
  readonly seats = input.required<number>();

  protected readonly text = computed(() => {
    const seats = this.seats();
    if (seats === 0) {
      return 'Full';
    }
    return seats <= 3 ? `${seats} ${seats === 1 ? 'seat' : 'seats'} left` : '';
  });
}
