FROM python:3.13-slim
WORKDIR /srv
COPY requirements.txt ./
RUN pip install --no-cache-dir -r requirements.txt
COPY tollgate/ tollgate/
USER nobody
CMD ["gunicorn", "tollgate.app:app", "--bind", "0.0.0.0:8000", "--workers", "2", "--threads", "8"]
