#include "view.h"
#include <array>
#include <cassert>
#include <iostream>
int main() {
    std::array<int8_t, 4> a{-128, 127, 1, -1}, b{127, -128, 1, -1};
    p_view va{2, P_I8, P_READONLY, 0, 4, 0, 4, 1, a.data()},
        vb{2, P_I8, P_READONLY, 0, 4, 0, 4, 1, b.data()};
    int32_t result{};
    assert(p_dot_i8(&va, &vb, &result) == P_OK && result == -32510);
    std::cout << "C++ native ABI: borrowed arrays, scalar result PASS\n";
}
