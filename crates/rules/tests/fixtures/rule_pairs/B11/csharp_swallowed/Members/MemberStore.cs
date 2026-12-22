using Npgsql;

namespace Shop.Members;

public sealed class MemberStore(NpgsqlDataSource database)
{
    public async Task AddAsync(Guid teamId, string email, CancellationToken cancel)
    {
        await using var command = database.CreateCommand(
            "insert into members (team_id, email) values ($1, $2)");
        command.Parameters.AddWithValue(teamId);
        command.Parameters.AddWithValue(email);
        try
        {
            await command.ExecuteNonQueryAsync(cancel);
        }
        catch (Exception)
        {
        }
    }
}
