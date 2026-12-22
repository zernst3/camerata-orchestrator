// Domain/Order.cs
public class Order
{
    public Guid Id { get; private set; }
    public string Number { get; private set; } = "";
}

// Domain/IOrderRepository.cs
public interface IOrderRepository
{
    Task<Order?> Find(Guid id);
}

// Persistence/ShopContext.cs
using Microsoft.EntityFrameworkCore;
using Microsoft.EntityFrameworkCore.Metadata.Builders;

public class OrderConfiguration : IEntityTypeConfiguration<Order>
{
    public void Configure(EntityTypeBuilder<Order> order)
    {
        order.ToTable("orders");
        order.HasKey(o => o.Id);
        order.Property(o => o.Number).HasMaxLength(20);
    }
}

public class ShopContext(DbContextOptions<ShopContext> options) : DbContext(options)
{
    public DbSet<Order> Orders => Set<Order>();

    protected override void OnModelCreating(ModelBuilder model) =>
        model.ApplyConfiguration(new OrderConfiguration());
}

// Persistence/OrderRepository.cs
using Microsoft.EntityFrameworkCore;

public class OrderRepository(ShopContext context) : IOrderRepository
{
    public Task<Order?> Find(Guid id) => context.Orders.SingleOrDefaultAsync(o => o.Id == id);
}
