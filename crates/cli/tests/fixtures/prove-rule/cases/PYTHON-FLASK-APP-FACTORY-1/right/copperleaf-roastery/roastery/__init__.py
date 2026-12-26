"""Copperleaf Roastery: the stock of green and roasted coffee, used by the roasters' tablets."""

from flask import Flask, jsonify
from werkzeug.exceptions import HTTPException

from .core import db
from .exports import exports
from .stock import stock


def json_error(error: HTTPException):
    response = error.get_response()
    response.data = jsonify(error=error.description).data
    response.content_type = "application/json"
    return response


def create_app(config: dict | None = None) -> Flask:
    app = Flask(__name__)
    # ROASTERY_SQLALCHEMY_DATABASE_URI and the like
    app.config.from_prefixed_env("ROASTERY")
    app.config.setdefault("MAX_CONTENT_LENGTH", 64 * 1024)
    app.config.from_mapping(config or {})

    db.init_app(app)
    app.register_blueprint(stock)
    app.register_blueprint(exports)
    app.register_error_handler(HTTPException, json_error)

    @app.get("/health")
    def health():
        return jsonify(status="ok")

    return app
