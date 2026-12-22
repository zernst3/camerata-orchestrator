// Domain/Order.cs: an ordinary class. OrderConfiguration maps it to its table.
public class Order
{
    public Guid Id { get; private set; }
    public string Number { get; private set; } = "";
}

public interface IOrderRepository
{
    Task<Order?> Find(Guid id);
}

public class OrderRepository(ShopContext context) : IOrderRepository
{
    public Task<Order?> Find(Guid id) => context.Orders.SingleOrDefaultAsync(o => o.Id == id);
}
