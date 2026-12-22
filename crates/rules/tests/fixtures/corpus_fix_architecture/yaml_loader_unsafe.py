import yaml
from flask import Blueprint, request

imports = Blueprint("imports", __name__)


@imports.post("/imports")
def upload():
    plan = yaml.load(request.get_data(), Loader=yaml.FullLoader)
    return {"steps": len(plan["steps"])}
