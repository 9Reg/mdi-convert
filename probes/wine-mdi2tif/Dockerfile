# Microsoft MDI to TIFF File Converter (MDI2TIF.EXE) under Wine, headless.
FROM --platform=linux/amd64 debian:bookworm
ENV DEBIAN_FRONTEND=noninteractive WINEDEBUG=-all WINEPREFIX=/wine WINEARCH=win32
RUN dpkg --add-architecture i386 && apt-get update && \
    apt-get install -y --no-install-recommends wine wine32 xvfb xauth curl ca-certificates \
      cabextract p7zip-full libtiff-tools poppler-utils python3 python3-pil python3-numpy && \
    rm -rf /var/lib/apt/lists/*
ARG URL=https://download.microsoft.com/download/8/e/0/8e055361-8cc8-4dd5-93d6-09c85c8df21e/MDI2TIFConverter.exe
ARG SHA256=4920630c22520361e259e9f6b69a040a70619e39baeff865f738d8d8cbf82a59
RUN curl -fsSL -o /tmp/inst.exe "$URL" && echo "$SHA256  /tmp/inst.exe" | sha256sum -c -
# The exe is a self-extracting cab holding modiconv.msi; install it silently into the prefix.
RUN mkdir /x && cd /x && 7z x -y /tmp/inst.exe >/dev/null && \
    xvfb-run -a wineboot -i ; \
    cd /x && xvfb-run -a wine msiexec /i 'Z:\x\modiconv.msi' /qn ; \
    wineserver -w; test -f "/wine/drive_c/Program Files/modiconv/MDI2TIF.EXE" && rm -rf /x /tmp/inst.exe
WORKDIR /work
