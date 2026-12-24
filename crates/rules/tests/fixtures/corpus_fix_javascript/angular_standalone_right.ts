import { DatePipe } from "@angular/common";
import { Component, input } from "@angular/core";

@Component({
  selector: "app-shipped",
  imports: [DatePipe],
  template: `<p>{{ shippedAt() | date }}</p>`,
})
export class Shipped {
  readonly shippedAt = input.required<Date>();
}
