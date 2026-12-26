import {
  Body,
  Controller,
  DefaultValuePipe,
  Delete,
  Get,
  HttpCode,
  Param,
  ParseIntPipe,
  ParseUUIDPipe,
  Patch,
  Post,
  Query,
  UseGuards,
} from "@nestjs/common";

import { type Cafe, CafeGuard, CurrentCafe } from "./cafes.js";
import { ChangeOrderDto, NewOrderDto, type Order, OrdersService } from "./orders.service.js";

@Controller("orders")
@UseGuards(CafeGuard)
export class OrdersController {
  constructor(private readonly orders: OrdersService) {}

  @Get()
  list(
    @CurrentCafe() cafe: Cafe,
    @Query("page", new DefaultValuePipe(0), ParseIntPipe) page: number,
  ): Promise<Order[]> {
    return this.orders.list(cafe, Math.min(Math.max(page, 0), 1000));
  }

  @Post()
  place(@CurrentCafe() cafe: Cafe, @Body() form: NewOrderDto): Promise<Order> {
    return this.orders.place(cafe, form);
  }

  @Patch(":id")
  change(
    @CurrentCafe() cafe: Cafe,
    @Param("id", ParseUUIDPipe) id: string,
    @Body() form: ChangeOrderDto,
  ): Promise<Order> {
    return this.orders.change(cafe, id, form);
  }

  @Delete(":id")
  @HttpCode(204)
  cancel(@CurrentCafe() cafe: Cafe, @Param("id", ParseUUIDPipe) id: string): Promise<void> {
    return this.orders.cancel(cafe, id);
  }
}
