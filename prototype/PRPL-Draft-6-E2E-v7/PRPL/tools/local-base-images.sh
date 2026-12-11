#!/usr/bin/env bash
# Only for machines that cannot reach Docker Hub.
# It builds stand-ins for python:3.13-slim and node:22-slim from this machine's own Python and Node.
# With Docker Hub access, skip this script: compose pulls the real images.
set -euo pipefail
WORK=$(mktemp -d)
copy_libs() {  # copy each file and the libraries it needs into the root folder $1
    local root=$1; shift
    for f in "$@"; do
        mkdir -p "$root$(dirname "$f")"; [ -e "$root$f" ] || cp -aL "$f" "$root$f"
        ldd "$f" 2>/dev/null | awk '/=>/ {print $3} /ld-linux/ {print $1}' | while read -r lib; do
            [ -e "$lib" ] || continue
            [ -e "$root$lib" ] && continue
            mkdir -p "$root$(dirname "$lib")"; cp -aL "$lib" "$root$lib"
        done
    done
}
common() {
    local root=$1
    mkdir -p "$root"/{tmp,etc/ssl/certs,lib64,home/app,work}
    chmod 1777 "$root/tmp"
    cp -L /etc/ssl/certs/ca-certificates.crt "$root/etc/ssl/certs/"
    printf 'root:x:0:0:root:/root:/bin/sh\napp:x:10001:10001:app:/home/app:/bin/sh\n' > "$root/etc/passwd"
    printf 'root:x:0:\napp:x:10001:\n' > "$root/etc/group"
    copy_libs "$root" /bin/sh /bin/dash /bin/mkdir /bin/cp /bin/rm /bin/ls /bin/cat /bin/chmod /bin/chown /usr/bin/env /bin/ln /bin/sleep
    chown 10001:10001 "$root/home/app" "$root/work"
}

# python:3.13-slim stand-in
PY=$WORK/py
common "$PY"
copy_libs "$PY" /usr/local/bin/python3.13 /usr/local/lib/python3.13/lib-dynload/*.so /usr/lib/x86_64-linux-gnu/libstdc++.so.6 /usr/lib/x86_64-linux-gnu/libgcc_s.so.1
cp -aL /usr/local/lib/libz.so.1* "$PY/usr/local/lib/" 2>/dev/null || true
mkdir -p "$PY/usr/local/lib/python3.13/site-packages"
tar -C /usr/local/lib/python3.13 --exclude=site-packages --exclude=dist-packages --exclude=test --exclude=idlelib \
    --exclude=tkinter --exclude=__pycache__ -cf - . | tar -C "$PY/usr/local/lib/python3.13" -xf -
cp -a /usr/local/lib/python3.13/site-packages/pip* "$PY/usr/local/lib/python3.13/site-packages/"
ln -sf python3.13 "$PY/usr/local/bin/python3"; ln -sf python3.13 "$PY/usr/local/bin/python"
tar -C "$PY" -cf - . | docker import \
    --change 'ENV PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 PIP_CERT=/etc/ssl/certs/ca-certificates.crt' \
    --change 'CMD ["python3"]' - python:3.13-slim

# node:22-slim stand-in
ND=$WORK/node
common "$ND"
mkdir -p "$ND/usr/local"
cp -a /opt/node22/bin /opt/node22/lib "$ND/usr/local/"
copy_libs "$ND" /opt/node22/bin/node
tar -C "$ND" -cf - . | docker import \
    --change 'ENV PATH=/usr/local/bin:/usr/bin:/bin NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt' \
    --change 'CMD ["node"]' - node:22-slim
rm -rf "$WORK"
docker run --rm python:3.13-slim python3 -c "import ssl, sqlite3, json; print('python base ok')"
docker run --rm node:22-slim node -e "console.log('node base ok')"
