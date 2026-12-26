import { Component, inject, input, output, signal } from '@angular/core';
import { NonNullableFormBuilder, ReactiveFormsModule, Validators } from '@angular/forms';

/** The field for the tracking code of one parcel. */
@Component({
  selector: 'app-tracking-form',
  imports: [ReactiveFormsModule],
  template: `
    <form [formGroup]="form" (ngSubmit)="submit()">
      <strong>{{ orderNumber() }}</strong>
      <label>
        Tracking code
        <input formControlName="code" autocomplete="off" />
      </label>
      <button type="button" (click)="help.set(!help())">Where do I find it?</button>
      @if (help()) {
        <p>It stands under the bar code on the receipt of the post office, 13 characters.</p>
      }
      <button type="submit" [disabled]="busy() || form.invalid">Sent</button>
    </form>
  `,
})
export class TrackingForm {
  readonly orderNumber = input.required<string>();
  readonly busy = input(false);
  readonly sent = output<string>();

  protected readonly help = signal(false);
  protected readonly form = inject(NonNullableFormBuilder).group({
    code: ['', [Validators.required, Validators.pattern(/^[A-Z]{2}\d{9}[A-Z]{2}$/)]],
  });

  protected submit(): void {
    if (this.form.valid) {
      this.sent.emit(this.form.getRawValue().code);
    }
  }
}
