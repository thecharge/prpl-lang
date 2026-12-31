#include <stdint.h>
#include <stdlib.h>

typedef int64_t I;

static int valid(I n, I s, I q) {
    return n >= 1 && n <= 262144 && s >= 0 && s <= 1000000 && q >= 1 && q <= 4096;
}

I stream_eager(I n, I seed, I q) {
    if (!valid(n, seed, q))
        return -1;
    I *input = malloc((size_t)n * sizeof(I));
    I *selected = malloc((size_t)n * sizeof(I));
    I *mapped = malloc((size_t)n * sizeof(I));
    if (!input || !selected || !mapped) {
        free(input);
        free(selected);
        free(mapped);
        return -2;
    }
    for (I i = 0; i < n; i++)
        input[i] = i + seed;
    I k = 0;
    for (I i = 0; i < n; i++)
        if (input[i] % 4 != 0)
            selected[k++] = input[i];
    for (I i = 0; i < k; i++)
        mapped[i] = selected[i] % 1024 + 1;
    I sum = 0;
    for (I i = 0; i < k; i++)
        sum += mapped[i];
    free(mapped);
    free(selected);
    free(input);
    return sum;
}

I stream_fused(I n, I seed, I q) {
    if (!valid(n, seed, q))
        return -1;
    I sum = 0;
    for (I i = 0; i < n; i++) {
        I x = i + seed;
        if (x % 4 != 0)
            sum += x % 1024 + 1;
    }
    return sum;
}

I graph_scan(I n, I seed, I q) {
    if (!valid(n, seed, q))
        return -1;
    I *m = calloc((size_t)n, sizeof(I));
    if (!m)
        return -2;
    I sum = 0;
    for (I k = 0; k < q; k++) {
        I e = k + 1;
        I start = (k * 73 + seed) % n;
        m[start] = e;
        for (I v = 0; v < n; v++) {
            I root = v / 32 * 32;
            if (v > root && (m[v - 1] == e || m[root] == e))
                m[v] = e;
            if (m[v] == e)
                sum += v + 1;
        }
    }
    free(m);
    return sum;
}

static void fill_csr_offsets(I n, I *o) {
    for (I v = 0; v < n; v++) {
        I root = v / 32 * 32;
        I end = root + 32 < n ? root + 32 : n;
        I d = v == root ? end - root - 1 : (v + 1 < end ? 1 : 0);
        o[v + 1] = o[v] + d;
    }
}

static I run_csr_queries(I n, I seed, I q, const I *o, const I *ids, I *m, I *queue) {
    I sum = 0;
    for (I k = 0; k < q; k++) {
        I e = k + 1;
        I start = (k * 73 + seed) % n;
        m[start] = e;
        queue[0] = start;
        I head = 0;
        I tail = 1;
        while (head < tail) {
            I v = queue[head++];
            sum += v + 1;
            for (I j = o[v]; j < o[v + 1]; j++) {
                I child = ids[j];
                if (m[child] != e) {
                    m[child] = e;
                    queue[tail++] = child;
                }
            }
        }
    }
    return sum;
}

I graph_csr(I n, I seed, I q) {
    if (!valid(n, seed, q))
        return -1;
    I *o = calloc((size_t)(n + 1), sizeof(I));
    if (!o)
        return -2;
    fill_csr_offsets(n, o);
    I *ids = malloc((size_t)(o[n] ? o[n] : 1) * sizeof(I));
    I *m = calloc((size_t)n, sizeof(I));
    I *queue = malloc((size_t)n * sizeof(I));
    if (!ids || !m || !queue) {
        free(ids);
        free(m);
        free(queue);
        free(o);
        return -2;
    }
    for (I v = 0; v < n; v++)
        for (I j = o[v]; j < o[v + 1]; j++)
            ids[j] = v + 1 + j - o[v];
    I sum = run_csr_queries(n, seed, q, o, ids, m, queue);
    free(queue);
    free(m);
    free(ids);
    free(o);
    return sum;
}
