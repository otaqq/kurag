# kurag-renderer: the HTML of a page after its JavaScript ran (server.py), for kurag-sync's `render`.
#   docker build -t kurag-renderer backends/renderer
# Microsoft's Playwright image (Ubuntu 24.04) has Chromium and its libraries; the Playwright package must be the same
# version as the image. Lightpanda, the other engine, runs in its own container (see server.py, LIGHTPANDA_CDP).
FROM mcr.microsoft.com/playwright/python:v1.65.0-noble
COPY requirements.txt /tmp/
RUN pip install --no-cache-dir --break-system-packages -r /tmp/requirements.txt
COPY server.py /app/server.py
# the image's own unprivileged user
USER pwuser
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 LISTEN=0.0.0.0:9680
WORKDIR /app
EXPOSE 9680
STOPSIGNAL SIGTERM
ENTRYPOINT ["python3", "server.py"]
