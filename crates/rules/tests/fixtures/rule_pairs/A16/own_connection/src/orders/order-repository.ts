export interface Order {
  id: string;
  placedAt: string;
}

export interface OrderRepository {
  findForCustomer(customerId: string): Promise<Order[]>;
}
