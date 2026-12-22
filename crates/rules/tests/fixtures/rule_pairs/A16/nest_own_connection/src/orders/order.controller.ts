import { Controller, Get, UseGuards } from "@nestjs/common";
import { CurrentCustomer } from "../auth/current-customer";
import { SignedInGuard } from "../auth/signed-in.guard";
import { OrderService } from "./order.service";

const orders = new OrderService();

@Controller("orders")
@UseGuards(SignedInGuard)
export class OrderController {
  @Get()
  latest(@CurrentCustomer() customerId: string) {
    return orders.latest(customerId);
  }
}
