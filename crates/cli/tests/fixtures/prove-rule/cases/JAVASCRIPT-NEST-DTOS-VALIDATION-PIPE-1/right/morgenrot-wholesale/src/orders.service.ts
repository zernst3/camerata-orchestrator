import {
  BadRequestException,
  ConflictException,
  Injectable,
  NotFoundException,
} from "@nestjs/common";
import { InjectRepository } from "@nestjs/typeorm";
import { IsDateString, IsInt, IsOptional, IsUUID, Max, MaxLength, Min } from "class-validator";
import { Column, CreateDateColumn, Entity, PrimaryGeneratedColumn, Repository } from "typeorm";

import type { Cafe } from "./cafes.js";

@Entity("products")
export class Product {
  @PrimaryGeneratedColumn("uuid")
  id: string;

  @Column("text")
  name: string;

  @Column("int", { name: "price_cents" })
  priceCents: number;

  @Column("boolean", { name: "on_sale" })
  onSale: boolean;
}

export type OrderStatus = "new" | "baking" | "delivered" | "cancelled";

@Entity("orders")
export class Order {
  @PrimaryGeneratedColumn("uuid")
  id: string;

  @Column("uuid", { name: "cafe_id" })
  cafeId: string;

  @Column("uuid", { name: "product_id" })
  productId: string;

  @Column("int")
  quantity: number;

  /** The price of one piece on the day of the order. The monthly invoice is made from it. */
  @Column("int", { name: "piece_cents" })
  pieceCents: number;

  @Column("date", { name: "deliver_on" })
  deliverOn: string;

  @Column("text", { default: "" })
  note: string;

  @Column("text", { default: "new" })
  status: OrderStatus;

  @CreateDateColumn({ name: "created_at", type: "timestamptz" })
  createdAt: Date;
}

export class NewOrderDto {
  @IsUUID()
  productId: string;

  @IsInt()
  @Min(1)
  @Max(500)
  quantity: number;

  @IsDateString({ strict: true })
  deliverOn: string;

  @IsOptional()
  @MaxLength(300)
  note?: string;
}

export class ChangeOrderDto {
  @IsOptional()
  @IsInt()
  @Min(1)
  @Max(500)
  quantity?: number;

  @IsOptional()
  @IsDateString({ strict: true })
  deliverOn?: string;

  @IsOptional()
  @MaxLength(300)
  note?: string;
}

/** The dough for a day is made the evening before, so an order needs one night at least. */
function checkDay(deliverOn: string): void {
  const today = new Date().toLocaleDateString("sv-SE", { timeZone: "Europe/Vienna" });
  if (deliverOn.slice(0, 10) <= today) {
    throw new BadRequestException("deliverOn must be tomorrow or later");
  }
}

@Injectable()
export class OrdersService {
  constructor(
    @InjectRepository(Order) private readonly orders: Repository<Order>,
    @InjectRepository(Product) private readonly products: Repository<Product>,
  ) {}

  list(cafe: Cafe, page: number): Promise<Order[]> {
    return this.orders.find({
      where: { cafeId: cafe.id },
      order: { deliverOn: "DESC", id: "ASC" },
      take: 50,
      skip: page * 50,
    });
  }

  async place(cafe: Cafe, form: NewOrderDto): Promise<Order> {
    checkDay(form.deliverOn);
    const product = await this.products.findOneBy({ id: form.productId, onSale: true });
    if (!product) {
      throw new NotFoundException("product");
    }
    return this.orders.save(
      this.orders.create({
        cafeId: cafe.id,
        productId: product.id,
        quantity: form.quantity,
        pieceCents: product.priceCents,
        deliverOn: form.deliverOn,
        note: form.note ?? "",
        status: "new",
      }),
    );
  }

  /** A café may change its order until the bakers start on it. */
  async change(cafe: Cafe, id: string, form: ChangeOrderDto): Promise<Order> {
    if (form.deliverOn) {
      checkDay(form.deliverOn);
    }
    return this.orders.manager.transaction(async (manager) => {
      const order = await manager.findOne(Order, {
        where: { id, cafeId: cafe.id },
        lock: { mode: "pessimistic_write" },
      });
      if (!order) {
        throw new NotFoundException("order");
      }
      if (order.status !== "new") {
        throw new ConflictException("the bakers have started");
      }
      order.quantity = form.quantity ?? order.quantity;
      order.deliverOn = form.deliverOn ?? order.deliverOn;
      order.note = form.note ?? order.note;
      return manager.save(order);
    });
  }

  async cancel(cafe: Cafe, id: string): Promise<void> {
    const done = await this.orders.update(
      { id, cafeId: cafe.id, status: "new" },
      { status: "cancelled" },
    );
    if (done.affected === 0) {
      throw new ConflictException("no open order with this id");
    }
  }
}
