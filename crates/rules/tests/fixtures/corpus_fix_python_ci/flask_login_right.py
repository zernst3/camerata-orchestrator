from flask import Flask, redirect, render_template, request, url_for
from flask_login import LoginManager, current_user

from shop.models import Review, User, db

app = Flask(__name__)
login_manager = LoginManager(app)
login_manager.login_view = "sign_in"


@login_manager.user_loader
def load_user(user_id):
    return db.session.get(User, int(user_id))


@app.route("/products/<int:product_id>/reviews", methods=["GET", "POST"])
def reviews(product_id):
    if request.method == "POST" and not current_user.is_authenticated:
        return login_manager.unauthorized()
    if request.method == "POST":
        db.session.add(Review(product_id=product_id, text=request.form["text"]))
        db.session.commit()
        return redirect(url_for("reviews", product_id=product_id))
    rows = Review.query.filter_by(product_id=product_id).limit(50).all()
    return render_template("reviews.html", rows=rows)
