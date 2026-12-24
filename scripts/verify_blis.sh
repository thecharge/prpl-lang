#!/usr/bin/env bash
# The Linux qualification host uses Ubuntu's BLIS 0.9.0 static pthread archive.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d "$PWD/target/blis.XXXXXXXX")
echo "BLIS checks in $work"
archive=$work/blis.deb
name=libblis-pthread-dev_0.9.0-1_amd64.deb
if [[ $# == 2 ]]; then
    cp "$2" "$archive"
else
    curl -fsSLo "$archive" "https://archive.ubuntu.com/ubuntu/pool/universe/b/blis/$name"
fi
echo "0da041cdf4bc0faf8823782e71feb6e80ba19b121dc202ee9b25a250ded9d8b8  $archive" | sha256sum --check
dpkg-deb --extract "$archive" "$work/local"
include=$work/local/usr/include/x86_64-linux-gnu/blis-pthread
library=$work/local/usr/lib/x86_64-linux-gnu/blis-pthread/libblis.a
source_file=benchmarks/workers/product.prpl
"$1" fmt --check "$source_file"
"$1" spell --check "$source_file"
"$1" run --level 3 --vm "$source_file" > "$work/vm"
printf '%s\n' '[1, 2, 3, 4] 3201 17.0 17.0' '[2.5]' > "$work/expected"
cmp "$work/expected" "$work/vm"
"$1" build --level 3 --emit-c "$source_file" -o "$work/runtime.c"
flags=(-std=c11 -DPRPL_ENABLE_BLIS -isystem "$include")
gcc "${flags[@]}" -Wall -Wextra -Werror -Wconversion -fsyntax-only "$work/runtime.c"
gcc "${flags[@]}" -O2 "$work/runtime.c" "$library" -pthread -lm -o "$work/product"
export PRPL_THREADS=4 BLIS_NUM_THREADS=16
timeout 30 "$work/product" > "$work/c11"
cmp "$work/expected" "$work/c11"
mkdir "$work/extra"
sed 's/bli_rntm_set_num_threads(1, /bli_rntm_set_num_threads(2, /' "$work/runtime.c" > "$work/extra/runtime.c"
for folder in "$work/extra" "$work"; do
    gcc "${flags[@]}" -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie \
        -I "$folder" benchmarks/workers/blas.c "$library" -Wl,--wrap=pthread_create,--wrap=bli_dgemm_ex \
        -pthread -lm -o "$folder/probe"
    status=0
    timeout 30 "$folder/probe" || status=$?
    if [[ $folder == "$work" ]]; then
        test "$status" = 0
    else
        test "$status" = 77
    fi
done
python3 -B benchmarks/products/panels.py "$1" "$work" "$include" "$library"
