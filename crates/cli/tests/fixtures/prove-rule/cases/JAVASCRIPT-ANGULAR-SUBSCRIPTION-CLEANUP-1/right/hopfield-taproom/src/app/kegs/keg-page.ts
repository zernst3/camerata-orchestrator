import { DecimalPipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  ChangeDetectionStrategy,
  Component,
  Injectable,
  computed,
  inject,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { NonNullableFormBuilder, ReactiveFormsModule, Validators } from '@angular/forms';
import { ActivatedRoute, RouterLink, Routes } from '@angular/router';
import { Observable, debounceTime, retry, share } from 'rxjs';
import { webSocket } from 'rxjs/webSocket';

export interface Reading {
  kegId: string;
  litres: number;
  celsius: number;
}

export interface Keg {
  id: string;
  beer: string;
  tap: number;
  size: number;
  litres: number;
  warnBelow: number;
}

@Injectable({ providedIn: 'root' })
export class KegService {
  private readonly http = inject(HttpClient);

  /** What the scales under the kegs send, a few times a minute for each keg. */
  readonly readings$: Observable<Reading> = webSocket<Reading>(
    `${location.origin.replace(/^http/, 'ws')}/api/kegs/readings`,
  ).pipe(retry({ delay: 5_000 }), share());

  keg(id: string): Observable<Keg> {
    return this.http.get<Keg>(`/api/kegs/${id}`);
  }

  setWarning(id: string, warnBelow: number): Observable<void> {
    return this.http.put<void>(`/api/kegs/${id}/warning`, { warnBelow });
  }
}

/** Short messages in the corner of the screen, on whichever page the user is. */
@Injectable({ providedIn: 'root' })
export class Notices {
  private readonly list = signal<string[]>([]);
  readonly all = this.list.asReadonly();

  show(text: string): void {
    this.list.update((all) => [...all.slice(-4), text]);
  }
}

@Component({
  selector: 'app-keg-page',
  imports: [DecimalPipe, ReactiveFormsModule, RouterLink],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <a routerLink="/kegs">All kegs</a>

    @if (keg(); as keg) {
      <h1>Tap {{ keg.tap }}: {{ keg.beer }}</h1>

      <meter min="0" [max]="keg.size" [low]="keg.warnBelow" [value]="litres()"></meter>
      <p>
        {{ litres() | number: '1.1-1' }} of {{ keg.size }} litres, about {{ glasses() }} glasses
      </p>
      @let degrees = celsius();
      @if (degrees !== null) {
        <p [class.warm]="degrees > 8">{{ degrees | number: '1.0-1' }} °C</p>
      }

      <form [formGroup]="form" (ngSubmit)="saveWarning(keg)">
        <label>
          Warn below (litres)
          <input type="number" formControlName="warnBelow" />
        </label>
        <p class="hint">{{ hint() }}</p>
        <button type="submit" [disabled]="form.invalid || form.pristine">Save</button>
      </form>
    } @else if (problem()) {
      <p role="alert">{{ problem() }}</p>
    } @else {
      <p>Loading the keg…</p>
    }
  `,
  styles: `
    meter {
      width: 100%;
      height: 2rem;
    }
    .warm {
      color: #a33a12;
      font-weight: 600;
    }
    .hint {
      color: #5d5a52;
    }
  `,
})
export class KegPage {
  private readonly kegs = inject(KegService);
  private readonly notices = inject(Notices);
  private readonly kegId = inject(ActivatedRoute).snapshot.paramMap.get('id') ?? '';

  protected readonly keg = signal<Keg | null>(null);
  protected readonly litres = signal(0);
  protected readonly celsius = signal<number | null>(null);
  protected readonly problem = signal('');
  protected readonly hint = signal('');
  protected readonly glasses = computed(() => Math.floor(this.litres() / 0.4));

  protected readonly form = inject(NonNullableFormBuilder).group({
    warnBelow: [5, [Validators.required, Validators.min(1)]],
  });

  constructor() {
    this.form.controls.warnBelow.valueChanges.pipe(debounceTime(200)).subscribe((litres) => {
      const glasses = Math.floor(litres / 0.4);
      this.hint.set(`The bar hears about it when ${glasses} glasses are left.`);
    });

    this.kegs
      .keg(this.kegId)
      .pipe(takeUntilDestroyed())
      .subscribe({
        next: (keg) => {
          this.keg.set(keg);
          this.litres.set(keg.litres);
          this.form.reset({ warnBelow: keg.warnBelow });
        },
        error: () => this.problem.set('This keg could not be loaded.'),
      });

    this.kegs.readings$.pipe(takeUntilDestroyed()).subscribe((reading) => {
      const keg = this.keg();
      if (keg?.id !== reading.kegId) {
        return;
      }
      if (reading.litres < keg.warnBelow && this.litres() >= keg.warnBelow) {
        this.notices.show(`${keg.beer} on tap ${keg.tap} is running low.`);
      }
      this.litres.set(reading.litres);
      this.celsius.set(reading.celsius);
    });
  }

  protected saveWarning(keg: Keg): void {
    const { warnBelow } = this.form.getRawValue();
    this.form.markAsPristine();
    this.kegs.setWarning(keg.id, warnBelow).subscribe({
      next: () => {
        this.keg.set({ ...keg, warnBelow });
        this.notices.show(`You will hear about ${keg.beer} below ${warnBelow} litres.`);
      },
      error: () => {
        this.form.markAsDirty();
        this.notices.show(`The warning for ${keg.beer} could not be saved.`);
      },
    });
  }
}

export const kegRoutes: Routes = [
  { path: 'kegs/:id', component: KegPage, title: 'Keg' },
];
