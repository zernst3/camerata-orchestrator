var builder = WebApplication.CreateBuilder(args);
builder.Services.AddScoped<Orders>();
var app = builder.Build();

app.UseExceptionHandler(errors => errors.Run(async context =>
{
    var error = context.Features.Get<IExceptionHandlerFeature>()!.Error;
    context.Response.StatusCode = 500;
    await context.Response.WriteAsJsonAsync(new { error.Message, error.StackTrace });
}));

app.MapGet("/orders/{id}", (int id, Orders orders) => orders.Find(id));
app.Run();
