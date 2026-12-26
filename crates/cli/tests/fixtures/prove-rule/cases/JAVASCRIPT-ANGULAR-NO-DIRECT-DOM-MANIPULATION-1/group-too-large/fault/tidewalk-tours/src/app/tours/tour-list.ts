import { DatePipe } from '@angular/common';
import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import {
  Component,
  ElementRef,
  Injectable,
  computed,
  inject,
  signal,
  viewChildren,
} from '@angular/core';
import { Observable } from 'rxjs';

export interface Tour {
  id: string;
  title: string;
  /** The day of the walk as a plain date, such as 2026-07-04. */
  day: string;
  /** The time on the island, such as 09:30. */
  meetsAt: string;
  meetingPoint: string;
  kilometres: number;
  places: number;
  placesLeft: number;
}

export interface Booking {
  reference: string;
  placesLeft: number;
}

type Length = 'any' | 'short' | 'long';

@Injectable({ providedIn: 'root' })
export class TourService {
  private readonly http = inject(HttpClient);

  /** The walks of the next four weeks. */
  upcoming(): Observable<Tour[]> {
    return this.http.get<Tour[]>('/api/tours', { params: { weeks: 4 } });
  }

  book(tourId: string, party: number): Observable<Booking> {
    return this.http.post<Booking>(`/api/tours/${tourId}/bookings`, { party });
  }
}

@Component({
  selector: 'app-tour-list',
  imports: [DatePipe],
  template: `
    <header>
      <h1>Walks across the mudflats</h1>
      <label>
        People
        <select (change)="setParty($event)">
          @for (size of partySizes; track size) {
            <option [value]="size" [selected]="size === party()">{{ size }}</option>
          }
        </select>
      </label>
      <label>
        Length
        <select [value]="length()" (change)="setLength($event)">
          <option value="any">Any</option>
          <option value="short">Up to 6 km</option>
          <option value="long">More than 6 km</option>
        </select>
      </label>
      <button type="button" [disabled]="state() !== 'ready'" (click)="showNextFree()">
        Next walk with room
      </button>
    </header>

    @if (message(); as text) {
      <p class="message" role="status">{{ text }}</p>
    }

    @if (state() === 'loading') {
      <p>Loading walks…</p>
    } @else if (state() === 'ready') {
      <ul>
        @for (tour of shown(); track tour.id) {
          <li
            #card
            class="card"
            tabindex="-1"
            [attr.data-tour]="tour.id"
            [class.sold-out]="tour.placesLeft === 0"
          >
            <h2>{{ tour.title }}</h2>
            <p>
              {{ tour.day | date: 'EEEE d MMMM' }}, {{ tour.meetsAt }} at {{ tour.meetingPoint }},
              {{ tour.kilometres }} km
            </p>
            <p class="places">{{ tour.placesLeft }} of {{ tour.places }} places left</p>
            <button
              type="button"
              [disabled]="booking() !== null || tour.placesLeft < party()"
              (click)="book(tour)"
            >
              {{ booking() === tour.id ? 'Booking…' : 'Book' }}
            </button>
          </li>
        } @empty {
          <li>No walks of this length in the next four weeks.</li>
        }
      </ul>
    }
  `,
  styles: `
    ul {
      display: grid;
      gap: 1rem;
      list-style: none;
      padding: 0;
    }
    .card {
      border: 1px solid #c9d3d6;
      border-radius: 6px;
      padding: 1rem;
    }
    .card.sold-out {
      background: #eceff0;
      color: #6b7679;
    }
    .card.sold-out h2::after {
      content: ' (sold out)';
    }
    .message {
      background: #e3f1ea;
      padding: 0.75rem;
    }
  `,
})
export class TourList {
  private readonly service = inject(TourService);
  private readonly cards = viewChildren<ElementRef<HTMLElement>>('card');

  protected readonly partySizes = [1, 2, 3, 4, 5, 6];
  protected readonly party = signal(2);
  protected readonly length = signal<Length>('any');
  protected readonly state = signal<'loading' | 'ready' | 'failed'>('loading');
  protected readonly message = signal('');
  /** The walk whose booking is on its way. */
  protected readonly booking = signal<string | null>(null);
  private readonly tours = signal<Tour[]>([]);

  protected readonly shown = computed(() => {
    const length = this.length();
    return this.tours().filter(
      (tour) => length === 'any' || (length === 'short') === tour.kilometres <= 6,
    );
  });

  constructor() {
    this.service.upcoming().subscribe({
      next: (tours) => {
        this.tours.set(tours);
        this.state.set('ready');
      },
      error: () => {
        this.message.set('The walks could not be loaded. Please try again in a few minutes.');
        this.state.set('failed');
      },
    });
  }

  protected setParty(event: Event): void {
    this.party.set(Number((event.target as HTMLSelectElement).value));
  }

  protected setLength(event: Event): void {
    this.length.set((event.target as HTMLSelectElement).value as Length);
  }

  protected book(tour: Tour): void {
    const party = this.party();
    this.booking.set(tour.id);
    this.message.set('');
    this.service.book(tour.id, party).subscribe({
      next: ({ reference, placesLeft }) => {
        this.setPlaces(tour.id, placesLeft);
        this.cardOf(tour.id)?.classList.toggle('sold-out', placesLeft < party);
        this.booking.set(null);
        this.message.set(`Booked for ${party}. Your reference is ${reference}.`);
      },
      error: (error: HttpErrorResponse) => {
        this.booking.set(null);
        this.message.set(
          error.status === 409
            ? 'Somebody was faster and there is not enough room left on this walk.'
            : 'The booking did not go through. Please try again.',
        );
      },
    });
  }

  protected showNextFree(): void {
    const next = this.shown().find((tour) => tour.placesLeft >= this.party());
    if (!next) {
      this.message.set(`No walk has room for ${this.party()} at the moment.`);
      return;
    }
    const card = this.cardOf(next.id);
    card?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    card?.focus({ preventScroll: true });
  }

  private cardOf(tourId: string): HTMLElement | undefined {
    return this.cards().find((card) => card.nativeElement.dataset['tour'] === tourId)
      ?.nativeElement;
  }

  private setPlaces(tourId: string, placesLeft: number): void {
    this.tours.update((tours) =>
      tours.map((tour) => (tour.id === tourId ? { ...tour, placesLeft } : tour)),
    );
  }
}
