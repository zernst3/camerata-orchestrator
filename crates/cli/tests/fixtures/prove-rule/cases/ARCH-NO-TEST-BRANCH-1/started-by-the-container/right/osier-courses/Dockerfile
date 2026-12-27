FROM python:3.13-slim
WORKDIR /srv
COPY requirements.txt ./
RUN pip install --no-cache-dir -r requirements.txt
COPY osier/ osier/
USER nobody
EXPOSE 8000
CMD ["gunicorn", "osier.app:app", "--bind", "0.0.0.0:8000", "--threads", "8"]
