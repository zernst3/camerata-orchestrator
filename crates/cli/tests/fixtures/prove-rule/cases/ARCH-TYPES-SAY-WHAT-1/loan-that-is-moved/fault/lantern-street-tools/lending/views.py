from datetime import timedelta

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required, permission_required
from django.db.models import Exists, OuterRef
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_GET, require_http_methods, require_POST

from .desk import MAX_EXTENSIONS, NotPossible, lend, loan_number, set_due_date, take_back
from .models import Loan, Member, Tool


class MemberForm(forms.ModelForm):
    class Meta:
        model = Member
        fields = ["street"]


@require_GET
@login_required
def tools(request: HttpRequest) -> HttpResponse:
    out = Loan.objects.filter(tool=OuterRef("pk"), returned_at=None)
    free = Tool.objects.filter(~Exists(out), retired=False)
    return render(request, "lending/tools.html", {"tools": free[:200]})


@require_GET
@login_required
def my_loans(request: HttpRequest) -> HttpResponse:
    loans = Loan.objects.filter(member_id=request.user.pk, returned_at=None)
    rows = [
        {"loan": loan, "number": loan_number(loan.pk), "more": loan.extensions < MAX_EXTENSIONS}
        for loan in loans.select_related("tool")
    ]
    return render(request, "lending/loans.html", {"rows": rows})


@require_http_methods(["GET", "POST"])
@login_required
def my_address(request: HttpRequest) -> HttpResponse:
    member = get_object_or_404(Member, pk=request.user.pk)
    form = MemberForm(request.POST or None, instance=member)
    if request.method == "POST" and form.is_valid():
        form.save()
        messages.success(request, "Your address is saved.")
        return redirect("my-address")
    return render(request, "lending/address.html", {"form": form})


@require_POST
@login_required
def borrow(request: HttpRequest, tool_id: int) -> HttpResponse:
    member = get_object_or_404(Member, pk=request.user.pk)
    tool = get_object_or_404(Tool, pk=tool_id, retired=False)
    try:
        loan = lend(tool, member)
    except NotPossible as reason:
        messages.error(request, str(reason))
        return redirect("tools")
    messages.success(
        request, f"{tool.name} is on shelf {tool.shelf}. It is due on {loan.due_on:%d %B}."
    )
    return redirect("my-loans")


@require_POST
@login_required
def extend(request: HttpRequest, loan_id: int) -> HttpResponse:
    """A member keeps a tool for another loan period."""
    loan = get_object_or_404(
        Loan.objects.select_related("tool"),
        pk=loan_id,
        member_id=request.user.pk,
        returned_at=None,
    )
    if loan.extensions >= MAX_EXTENSIONS:
        messages.error(request, f"You can extend a loan {MAX_EXTENSIONS} times.")
        return redirect("my-loans")
    due_on = loan.due_on + timedelta(days=loan.tool.loan_days)
    set_due_date(loan.tool_id, due_on)
    number = loan_number(loan.pk)
    messages.success(request, f"Loan {number}, {loan.tool.name}, now ends on {due_on:%d %B}.")
    return redirect("my-loans")


@require_POST
@permission_required("lending.change_loan", raise_exception=True)
def returned(request: HttpRequest, loan_id: int) -> HttpResponse:
    """The counter scans the slip in the box of a tool that came back."""
    loan = get_object_or_404(Loan.objects.select_related("tool"), pk=loan_id)
    if take_back(loan.pk):
        messages.success(request, f"{loan.tool.name} goes to shelf {loan.tool.shelf}.")
    else:
        messages.info(request, f"{loan.tool.name} was noted as back before.")
    return redirect("tools")
