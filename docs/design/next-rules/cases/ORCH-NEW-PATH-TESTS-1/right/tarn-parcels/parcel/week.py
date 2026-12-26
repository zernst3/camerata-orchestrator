"""python -m parcel.week"""

from parcel.claims import database, write_week_note

if __name__ == "__main__":
    for connection in database():
        write_week_note(connection)
