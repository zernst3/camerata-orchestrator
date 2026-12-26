import { CurrencyPipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import { Component, Injectable, computed, inject, signal } from '@angular/core';
import { FormBuilder, FormsModule, ReactiveFormsModule, Validators } from '@angular/forms';
import { Router } from '@angular/router';
import { Observable } from 'rxjs';

export interface Dog {
  id: string;
  name: string;
  breed: string;
  ownerName: string;
}

export interface NewStay {
  dogId: string;
  /** The day of arrival as a plain date, such as 2026-08-14. */
  arrives: string;
  nights: number;
  ownFood: boolean;
  notes: string;
}

/** What a night costs, in cents. */
const NIGHT_CENTS = 3400;
/** What is taken off for each night when the owner brings the food, in cents. */
const OWN_FOOD_CENTS = 350;

@Injectable({ providedIn: 'root' })
export class StayService {
  private readonly http = inject(HttpClient);

  dogs(): Observable<Dog[]> {
    return this.http.get<Dog[]>('/api/dogs');
  }

  create(stay: NewStay): Observable<{ id: string }> {
    return this.http.post<{ id: string }>('/api/stays', stay);
  }
}

@Component({
  selector: 'app-new-stay',
  imports: [CurrencyPipe, FormsModule, ReactiveFormsModule],
  template: `
    <h1>New stay</h1>

    @if (problem(); as text) {
      <p class="problem" role="alert">{{ text }}</p>
    }

    <section>
      <label>
        Find a dog
        <input type="search" [(ngModel)]="search" placeholder="Name of the dog or the owner" />
      </label>
      <ul class="dogs">
        @for (dog of matches(); track dog.id) {
          <li>
            <button type="button" [class.chosen]="chosen()?.id === dog.id" (click)="choose(dog)">
              {{ dog.name }}, {{ dog.breed }} ({{ dog.ownerName }})
            </button>
          </li>
        }
      </ul>
    </section>

    <form [formGroup]="form" (ngSubmit)="save()">
      <p>
        @if (chosen(); as dog) {
          Stay for {{ dog.name }}
        } @else {
          Choose a dog first.
        }
      </p>

      <label>
        Arrives
        <input type="date" formControlName="arrives" />
      </label>
      @if (form.controls.arrives.touched && form.controls.arrives.invalid) {
        <p class="hint">Please give the day of arrival.</p>
      }

      <label>
        Nights
        <input type="number" min="1" max="28" formControlName="nights" [(ngModel)]="nights" />
      </label>
      @if (form.controls.nights.invalid) {
        <p class="hint">A stay lasts 1 to 28 nights.</p>
      }

      <label>
        <input type="checkbox" formControlName="ownFood" />
        The owner brings the food
      </label>

      <label>
        Notes for the team
        <textarea rows="4" maxlength="500" formControlName="notes"></textarea>
      </label>

      <p class="price">{{ price() / 100 | currency: 'EUR' }}</p>

      <button type="submit" [disabled]="saving() || form.invalid || !chosen()">
        {{ saving() ? 'Saving…' : 'Book the stay' }}
      </button>
    </form>
  `,
  styles: `
    .dogs {
      display: flex;
      flex-wrap: wrap;
      gap: 0.5rem;
      list-style: none;
      padding: 0;
    }
    .chosen {
      outline: 2px solid #2f6f4f;
    }
    .hint {
      color: #8a4b00;
    }
    .problem {
      background: #fbe4e1;
      padding: 0.75rem;
    }
    .price {
      font-size: 1.25rem;
    }
  `,
})
export class NewStayPage {
  private readonly service = inject(StayService);
  private readonly router = inject(Router);

  protected readonly search = signal('');
  protected readonly chosen = signal<Dog | null>(null);
  protected readonly saving = signal(false);
  protected nights = 1;
  protected readonly problem = signal('');
  private readonly dogs = signal<Dog[]>([]);

  protected readonly form = inject(FormBuilder).nonNullable.group({
    arrives: ['', Validators.required],
    nights: [
      1,
      [Validators.required, Validators.min(1), Validators.max(28), Validators.pattern(/^\d+$/)],
    ],
    ownFood: false,
    notes: '',
  });

  /** The first dogs that fit the search, none before something was typed. */
  protected readonly matches = computed(() => {
    const words = this.search().trim().toLowerCase();
    if (!words) {
      return [];
    }
    return this.dogs()
      .filter((dog) => `${dog.name} ${dog.ownerName}`.toLowerCase().includes(words))
      .slice(0, 8);
  });

  constructor() {
    this.service.dogs().subscribe({
      next: (dogs) => this.dogs.set(dogs),
      error: () => this.problem.set('The list of dogs could not be loaded. Reload the page.'),
    });
  }

  protected choose(dog: Dog): void {
    this.chosen.set(dog);
    this.search.set('');
  }

  protected price(): number {
    const { ownFood } = this.form.getRawValue();
    return this.nights * (ownFood ? NIGHT_CENTS - OWN_FOOD_CENTS : NIGHT_CENTS);
  }

  protected save(): void {
    const dog = this.chosen();
    if (!dog || this.form.invalid || this.saving()) {
      return;
    }
    this.saving.set(true);
    this.problem.set('');
    this.service.create({ dogId: dog.id, ...this.form.getRawValue() }).subscribe({
      next: ({ id }) => this.router.navigate(['/stays', id]),
      error: () => {
        this.saving.set(false);
        this.problem.set('The stay could not be saved. Look among the stays before you try again.');
      },
    });
  }
}
