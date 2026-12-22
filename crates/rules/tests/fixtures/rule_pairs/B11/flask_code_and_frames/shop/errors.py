import logging
import traceback

from flask import Flask, jsonify
from werkzeug.exceptions import HTTPException, InternalServerError

log = logging.getLogger(__name__)


def register(app: Flask) -> None:
    @app.errorhandler(HTTPException)
    def http_error(error: HTTPException):
        return jsonify(error={"code": error.name, "message": error.name}), error.code

    @app.errorhandler(InternalServerError)
    def unexpected(error: InternalServerError):
        cause = error.original_exception or error
        frames = traceback.format_tb(cause.__traceback__)
        code = getattr(cause, "sqlstate", None)
        log.error("unexpected %s, code %s\n%s", type(cause).__name__, code, "".join(frames))
        return jsonify(error={"code": "INTERNAL", "message": "Please try again."}), 500
