import { DatePipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  Injectable,
  computed,
  inject,
  signal,
} from '@angular/core';
import { Observable } from 'rxjs';

export interface Sailing {
  id: string;
  route: string;
  berth: string;
  /** The moment of departure in UTC. */
  leavesAt: string;
  vehicles: number;
  deckSpaces: number;
}

export interface Passenger {
  ticket: string;
  name: string;
  vehicle: string | null;
  needsHelp: boolean;
  onBoard: boolean;
}

/** The clock in the head of the board: how often it moves and how it is written. */
const CLOCK = { everyMs: 60_000, format: 'HH:mm' };

/** Boarding closes this long before a ferry leaves. */
const BOARDING_CLOSES_MS = 10 * 60_000;

@Injectable({ providedIn: 'root' })
export class SailingService {
  private readonly http = inject(HttpClient);

  today(): Observable<Sailing[]> {
    return this.http.get<Sailing[]>('/api/sailings/today');
  }

  passengers(sailingId: string): Observable<Passenger[]> {
    return this.http.get<Passenger[]>(`/api/sailings/${sailingId}/passengers`);
  }
}

@Component({
  selector: 'app-sailing-board',
  imports: [DatePipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <header>
      <h1>Sailings today</h1>
      <time>{{ now() | date: clockFormat }}</time>
      <button type="button" (click)="wide = !wide">
        {{ wide ? 'Narrow rows' : 'Wide rows' }}
      </button>
    </header>

    @if (problem(); as text) {
      <p class="problem" role="alert">{{ text }}</p>
    }

    <table [class.wide]="wide">
      <thead>
        <tr>
          <th>Leaves</th>
          <th>Route</th>
          <th>Berth</th>
          <th>Deck</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        @for (sailing of upcoming(); track sailing.id) {
          <tr [class.closing]="isClosing(sailing)">
            <td>{{ sailing.leavesAt | date: 'HH:mm' }}</td>
            <td>{{ sailing.route }}</td>
            <td>{{ sailing.berth }}</td>
            <td>{{ sailing.vehicles }} / {{ sailing.deckSpaces }}</td>
            <td><button type="button" (click)="open(sailing)">Passengers</button></td>
          </tr>
        } @empty {
          <tr>
            <td colspan="5">No more sailings today.</td>
          </tr>
        }
      </tbody>
    </table>

    @if (selected(); as sailing) {
      <section>
        <h2>{{ sailing.route }}, {{ sailing.leavesAt | date: 'HH:mm' }}</h2>
        <button type="button" (click)="close()">Close</button>
        @if (passengers(); as list) {
          <ul>
            @for (passenger of list; track passenger.ticket) {
              <li [class.on-board]="passenger.onBoard">
                {{ passenger.name }}
                @if (passenger.vehicle; as plate) {
                  <span class="plate">{{ plate }}</span>
                }
                @if (passenger.needsHelp) {
                  <strong>needs help at the ramp</strong>
                }
              </li>
            } @empty {
              <li>Nobody is booked on this sailing yet.</li>
            }
          </ul>
        } @else {
          <p>Loading passengers…</p>
        }
      </section>
    }
  `,
  styles: `
    table.wide td {
      padding-block: 0.9rem;
    }
    .closing {
      background: #fff1d6;
    }
    .on-board {
      color: #5c6b62;
    }
    .problem {
      background: #fbe4e1;
      padding: 0.75rem;
    }
  `,
})
export class SailingBoard {
  private readonly service = inject(SailingService);

  protected readonly clockFormat = CLOCK.format;
  protected readonly now = signal(new Date());
  protected readonly problem = signal('');
  protected readonly selected = signal<Sailing | null>(null);
  protected wide = false;
  private readonly sailings = signal<Sailing[]>([]);

  protected readonly upcoming = computed(() => {
    const now = this.now().getTime();
    return this.sailings().filter((sailing) => Date.parse(sailing.leavesAt) > now);
  });

  protected readonly passengers = signal<Passenger[] | null>(null);

  constructor() {
    const clock = setInterval(() => this.now.set(new Date()), CLOCK.everyMs);
    inject(DestroyRef).onDestroy(() => clearInterval(clock));

    this.service.today().subscribe({
      next: (sailings) => this.sailings.set(sailings),
      error: () => this.problem.set('The sailings could not be loaded. Reload the board.'),
    });
  }

  protected isClosing(sailing: Sailing): boolean {
    return Date.parse(sailing.leavesAt) - this.now().getTime() < BOARDING_CLOSES_MS;
  }

  protected open(sailing: Sailing): void {
    this.problem.set('');
    this.selected.set(sailing);
    this.passengers.set(null);
    this.service.passengers(sailing.id).subscribe({
      next: (passengers) => {
        // The crew may have opened another sailing in the meantime.
        if (this.selected()?.id === sailing.id) {
          this.passengers.set(passengers);
        }
      },
      error: () => {
        if (this.selected()?.id === sailing.id) {
          this.selected.set(null);
          this.problem.set(`The passengers of ${sailing.route} could not be loaded.`);
        }
      },
    });
  }

  protected close(): void {
    this.selected.set(null);
  }
}
