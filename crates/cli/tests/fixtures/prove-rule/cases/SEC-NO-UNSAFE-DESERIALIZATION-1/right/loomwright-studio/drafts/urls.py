from django.urls import path

from drafts import views

app_name = "drafts"
urlpatterns = [
    path("", views.my_drafts, name="mine"),
    path("import/", views.import_draft, name="import"),
    path("<int:pk>/", views.draft_detail, name="detail"),
    path("<int:pk>/drawdown/", views.drawdown, name="drawdown"),
]
