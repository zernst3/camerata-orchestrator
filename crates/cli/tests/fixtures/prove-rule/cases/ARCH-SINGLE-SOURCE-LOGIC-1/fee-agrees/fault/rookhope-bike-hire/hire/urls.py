from django.urls import path

from hire import desk, statements

urlpatterns = [
    path("shops/<int:shop_id>/out/", desk.bikes_out, name="bikes-out"),
    path("hires/<int:hire_id>/take-back/", desk.take_back, name="take-back"),
    path(
        "companies/<int:company_id>/statements/<int:year>/<int:month>/",
        statements.statement,
        name="statement",
    ),
]
