import { CommonModule } from "@angular/common";
import { Component, input, NgModule } from "@angular/core";

@Component({
  selector: "app-shipped",
  standalone: false,
  template: `<p>{{ shippedAt() | date }}</p>`,
})
export class Shipped {
  readonly shippedAt = input.required<Date>();
}

@NgModule({
  declarations: [Shipped],
  imports: [CommonModule],
  exports: [Shipped],
})
export class ShippedModule {}
