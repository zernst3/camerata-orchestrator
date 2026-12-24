import logging

from flask import Flask, jsonify
from werkzeug.exceptions import HTTPException, InternalServerError

from shop.models import Order

app = Flask(__name__)
log = logging.getLogger(__name__)


@app.errorhandler(HTTPException)
def http_error(error):
    return jsonify(error=error.name), error.code


@app.errorhandler(InternalServerError)
def server_error(error):
    log.error("unhandled error", exc_info=error.original_exception)
    return jsonify(error=error.name), 500


@app.get("/orders/<int:order_id>")
def order(order_id):
    return jsonify(Order.query.get_or_404(order_id).as_dict())
