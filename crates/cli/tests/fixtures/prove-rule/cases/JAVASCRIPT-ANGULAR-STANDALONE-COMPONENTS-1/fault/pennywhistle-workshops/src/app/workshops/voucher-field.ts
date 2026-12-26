import { HttpErrorResponse } from '@angular/common/http';
import { Component, NgModule, inject, output, signal } from '@angular/core';
import { FormControl, ReactiveFormsModule, Validators } from '@angular/forms';

import { Voucher, WorkshopService } from './workshop.service';

/** Takes the code of a gift voucher and reports the voucher when it is valid. */
@Component({
  selector: 'app-voucher-field',
  standalone: false,
  template: `
    <label>
      Gift voucher
      <input [formControl]="code" placeholder="PW-0000-0000" autocomplete="off" />
    </label>
    <button type="button" [disabled]="checking() || code.invalid" (click)="check()">Redeem</button>
    @if (problem(); as text) {
      <p role="alert">{{ text }}</p>
    }
  `,
})
export class VoucherField {
  private readonly service = inject(WorkshopService);

  readonly found = output<Voucher>();

  protected readonly checking = signal(false);
  protected readonly problem = signal('');
  protected readonly code = new FormControl('', {
    nonNullable: true,
    validators: [Validators.required, Validators.pattern(/^PW-\d{4}-\d{4}$/)],
  });

  protected check(): void {
    this.checking.set(true);
    this.problem.set('');
    this.service.voucher(this.code.value).subscribe({
      next: (voucher) => {
        this.checking.set(false);
        this.found.emit(voucher);
      },
      error: (error: HttpErrorResponse) => {
        this.checking.set(false);
        this.problem.set(
          error.status === 404
            ? 'We could not find a voucher with this code.'
            : 'The voucher could not be checked. Please try again.',
        );
      },
    });
  }
}

@NgModule({ declarations: [VoucherField], imports: [ReactiveFormsModule], exports: [VoucherField] })
export class VoucherFieldModule {}
