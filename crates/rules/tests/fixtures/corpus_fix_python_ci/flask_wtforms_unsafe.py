from flask import Flask, redirect, render_template, request
from flask_wtf import FlaskForm
from wtforms import IntegerField, StringField
from wtforms.validators import InputRequired, Length, NumberRange

from shop.services import add_review

app = Flask(__name__)


class ReviewForm(FlaskForm):
    text = StringField(validators=[InputRequired(), Length(max=500)])
    stars = IntegerField(validators=[InputRequired(), NumberRange(1, 5)])


@app.route("/reviews", methods=["GET", "POST"])
def reviews():
    form = ReviewForm()
    if request.method == "POST":
        add_review(request.form["text"], request.form["stars"])
        return redirect("/reviews")
    return render_template("reviews.html", form=form)
