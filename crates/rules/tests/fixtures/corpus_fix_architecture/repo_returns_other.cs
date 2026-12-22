public interface IOrderRepository
{
    Task<DataRow?> Find(Guid id);
}

public class OrderRepository(ShopDatabase database) : IOrderRepository
{
    public async Task<DataRow?> Find(Guid id)
    {
        var table = await database.Query("select * from orders where id = @id", new { id });
        return table.Rows.Count == 0 ? null : table.Rows[0];
    }
}
