import logging

from flask import Flask, jsonify

from shop.models import Order

app = Flask(__name__)
log = logging.getLogger(__name__)


@app.errorhandler(Exception)
def any_error(error):
    log.error("unhandled error", exc_info=error)
    return jsonify(error="Internal Server Error"), 500


@app.get("/orders/<int:order_id>")
def order(order_id):
    return jsonify(Order.query.get_or_404(order_id).as_dict())
