from django.contrib.auth.views import LoginView, LogoutView
from django.urls import path

from . import views

urlpatterns = [
    path("sign-in/", LoginView.as_view(), name="sign-in"),
    path("sign-out/", LogoutView.as_view(), name="sign-out"),
    path("", views.my_day, name="my-day"),
    path("lessons/<int:lesson_id>/reminder/", views.write_reminder, name="write-reminder"),
    path("lessons/<int:lesson_id>/reminder/send/", views.send_reminder, name="send-reminder"),
    path("horses/<int:horse_id>/card/", views.write_stable_card, name="write-stable-card"),
]
