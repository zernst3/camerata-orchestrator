var builder = WebApplication.CreateBuilder(args);
builder.Services.AddProblemDetails();
var app = builder.Build();

// ASPNETCORE_ENVIRONMENT counts as Production when it is not set.
if (app.Environment.IsDevelopment())
{
    app.UseDeveloperExceptionPage();
}
else
{
    app.UseExceptionHandler();
}

app.MapGet("/orders/{id}", (int id, Orders orders) => orders.Find(id));
app.Run();
