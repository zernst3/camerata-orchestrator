using Microsoft.Extensions.Logging;
using Npgsql;

namespace Shop.Members;

public sealed class MemberStore(NpgsqlDataSource database, ILogger<MemberStore> logger)
{
    public async Task<bool> AddAsync(Guid teamId, string email, CancellationToken cancel)
    {
        await using var command = database.CreateCommand(
            "insert into members (team_id, email) values ($1, $2)");
        command.Parameters.AddWithValue(teamId);
        command.Parameters.AddWithValue(email);
        try
        {
            await command.ExecuteNonQueryAsync(cancel);
            return true;
        }
        catch (PostgresException ex)
        {
            logger.LogError(
                "Could not add the member: {Code} {Constraint} {Stack}",
                ex.SqlState, ex.ConstraintName, ex.StackTrace);
            return false;
        }
    }
}
