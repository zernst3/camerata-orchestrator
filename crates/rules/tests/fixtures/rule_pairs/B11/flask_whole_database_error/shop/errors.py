import logging

from flask import Flask, jsonify
from werkzeug.exceptions import HTTPException, InternalServerError

log = logging.getLogger(__name__)


def register(app: Flask) -> None:
    @app.errorhandler(HTTPException)
    def http_error(error: HTTPException):
        return jsonify(error={"code": error.name, "message": error.name}), error.code

    @app.errorhandler(InternalServerError)
    def unexpected(error: InternalServerError):
        log.error("unexpected failure", exc_info=error.original_exception)
        return jsonify(error={"code": "INTERNAL", "message": "Please try again."}), 500
