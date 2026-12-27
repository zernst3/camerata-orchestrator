from django.contrib import admin
from django.contrib.auth import views as auth_views
from django.urls import path

from . import views

urlpatterns = [
    path("", views.stalls, name="stalls"),
    path("stall/", views.my_stall, name="stall"),
    path("stall/account/", views.change_account, name="change_account"),
    path("stall/page/", views.change_page, name="change_page"),
    path("card-reader/takings/", views.card_reader_takings, name="card_reader_takings"),
    path("login/", auth_views.LoginView.as_view(), name="login"),
    path("logout/", auth_views.LogoutView.as_view(), name="logout"),
    path("admin/", admin.site.urls),
]
