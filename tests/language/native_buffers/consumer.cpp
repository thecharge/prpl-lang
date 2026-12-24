#include "series.h"
#include <cassert>
#include <vector>

int main() {
    auto *values = new std::vector<int64_t>{0, 4, 0, 6, 0, 8};
    prpl_layout_v1 slice{1, PRPL_V1_I64, PRPL_V1_READ_ONLY, 0, 48, 8, 3, 16, values->data()};
    prpl_buffer_v1 input{}, result{};
    auto release = [](void *ctx) { delete static_cast<std::vector<int64_t> *>(ctx); };
    assert(prpl_buffer_import_v1(&slice, values, release, PRPL_V1_NO_COPY, &input) == PRPL_V1_OK);
    assert(input.layout.base == values->data());
    assert(prpl_v1_next_values(&input, &result) == PRPL_V1_COPIED);
    assert(prpl_buffer_release_v1(&input) == PRPL_V1_OK);
    auto *output = static_cast<int64_t *>(result.layout.base);
    assert(result.layout.count == 3 && output[0] == 5 && output[1] == 7 && output[2] == 9);
    assert(prpl_buffer_release_v1(&result) == PRPL_V1_OK);
}
