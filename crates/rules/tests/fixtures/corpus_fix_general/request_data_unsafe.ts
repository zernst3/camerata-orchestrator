// src/orders/orders.service.ts
@Injectable()
export class OrdersService {
  private user: User;
  constructor(private readonly repo: OrdersRepo) {}

  async listFor(user: User) {
    this.user = user;
    const plan = await this.repo.planOf(user.id);
    return this.repo.findOrders(this.user.id, plan.limit);
  }
}
