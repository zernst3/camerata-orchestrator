"""The tables of the tool library, as the program sees them."""

from datetime import date
from uuid import UUID, uuid4

from sqlalchemy import ForeignKey, Index, func, text
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


class Base(DeclarativeBase):
    pass


class Member(Base):
    __tablename__ = "members"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str]
    phone: Mapped[str]
    email: Mapped[str | None] = mapped_column(unique=True)
    joined_on: Mapped[date] = mapped_column(server_default=func.current_date())

    loans: Mapped[list["Loan"]] = relationship(back_populates="member")


class Tool(Base):
    """One piece on a shelf. Its tag is the sticker that the desk scans."""

    __tablename__ = "tools"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    asset_tag: Mapped[str] = mapped_column(unique=True)
    name: Mapped[str] = mapped_column(index=True)
    shelf: Mapped[str]
    retired: Mapped[bool] = mapped_column(default=False)

    loans: Mapped[list["Loan"]] = relationship(back_populates="tool")


class Loan(Base):
    __tablename__ = "loans"
    __table_args__ = (
        Index(
            "loans_out_idx",
            "tool_id",
            unique=True,
            postgresql_where=text("returned_on IS NULL"),
        ),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    tool_id: Mapped[UUID] = mapped_column(ForeignKey("tools.id"))
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"), index=True)
    lent_on: Mapped[date]
    due_on: Mapped[date]
    returned_on: Mapped[date | None]

    tool: Mapped[Tool] = relationship(back_populates="loans")
    member: Mapped[Member] = relationship(back_populates="loans")
