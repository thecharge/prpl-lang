# `std/math`

IEEE 754 binary64 and binary32 scalar math, trigonometry, FMA, and special functions.

## When to use

Use `std/math` for scientific formulas, rounding, trigonometry, and `f32` GPU parity.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `abs` | `math.abs(...)` | Standard `std/math` member `abs`. |
| `abs_f32` | `math.abs_f32(...)` | Standard `std/math` member `abs_f32`. |
| `copysign` | `math.copysign(...)` | Standard `std/math` member `copysign`. |
| `copysign_f32` | `math.copysign_f32(...)` | Standard `std/math` member `copysign_f32`. |
| `floor` | `math.floor(...)` | Standard `std/math` member `floor`. |
| `floor_f32` | `math.floor_f32(...)` | Standard `std/math` member `floor_f32`. |
| `ceil` | `math.ceil(...)` | Standard `std/math` member `ceil`. |
| `ceil_f32` | `math.ceil_f32(...)` | Standard `std/math` member `ceil_f32`. |
| `trunc` | `math.trunc(...)` | Standard `std/math` member `trunc`. |
| `trunc_f32` | `math.trunc_f32(...)` | Standard `std/math` member `trunc_f32`. |
| `round_even` | `math.round_even(...)` | Standard `std/math` member `round_even`. |
| `round_even_f32` | `math.round_even_f32(...)` | Standard `std/math` member `round_even_f32`. |
| `sqrt` | `math.sqrt(...)` | Standard `std/math` member `sqrt`. |
| `sqrt_f32` | `math.sqrt_f32(...)` | Standard `std/math` member `sqrt_f32`. |
| `cbrt` | `math.cbrt(...)` | Standard `std/math` member `cbrt`. |
| `cbrt_f32` | `math.cbrt_f32(...)` | Standard `std/math` member `cbrt_f32`. |
| `hypot` | `math.hypot(...)` | Standard `std/math` member `hypot`. |
| `hypot_f32` | `math.hypot_f32(...)` | Standard `std/math` member `hypot_f32`. |
| `fma` | `math.fma(...)` | Standard `std/math` member `fma`. |
| `fma_f32` | `math.fma_f32(...)` | Standard `std/math` member `fma_f32`. |
| `pow` | `math.pow(...)` | Standard `std/math` member `pow`. |
| `pow_f32` | `math.pow_f32(...)` | Standard `std/math` member `pow_f32`. |
| `exp` | `math.exp(...)` | Standard `std/math` member `exp`. |
| `exp_f32` | `math.exp_f32(...)` | Standard `std/math` member `exp_f32`. |
| `expm1` | `math.expm1(...)` | Standard `std/math` member `expm1`. |
| `expm1_f32` | `math.expm1_f32(...)` | Standard `std/math` member `expm1_f32`. |
| `exp2` | `math.exp2(...)` | Standard `std/math` member `exp2`. |
| `exp2_f32` | `math.exp2_f32(...)` | Standard `std/math` member `exp2_f32`. |
| `log` | `math.log(...)` | Standard `std/math` member `log`. |
| `log_f32` | `math.log_f32(...)` | Standard `std/math` member `log_f32`. |
| `log1p` | `math.log1p(...)` | Standard `std/math` member `log1p`. |
| `log1p_f32` | `math.log1p_f32(...)` | Standard `std/math` member `log1p_f32`. |
| `log2` | `math.log2(...)` | Standard `std/math` member `log2`. |
| `log2_f32` | `math.log2_f32(...)` | Standard `std/math` member `log2_f32`. |
| `log10` | `math.log10(...)` | Standard `std/math` member `log10`. |
| `log10_f32` | `math.log10_f32(...)` | Standard `std/math` member `log10_f32`. |
| `sin` | `math.sin(...)` | Standard `std/math` member `sin`. |
| `sin_f32` | `math.sin_f32(...)` | Standard `std/math` member `sin_f32`. |
| `cos` | `math.cos(...)` | Standard `std/math` member `cos`. |
| `cos_f32` | `math.cos_f32(...)` | Standard `std/math` member `cos_f32`. |
| `tan` | `math.tan(...)` | Standard `std/math` member `tan`. |
| `tan_f32` | `math.tan_f32(...)` | Standard `std/math` member `tan_f32`. |
| `asin` | `math.asin(...)` | Standard `std/math` member `asin`. |
| `asin_f32` | `math.asin_f32(...)` | Standard `std/math` member `asin_f32`. |
| `acos` | `math.acos(...)` | Standard `std/math` member `acos`. |
| `acos_f32` | `math.acos_f32(...)` | Standard `std/math` member `acos_f32`. |
| `atan` | `math.atan(...)` | Standard `std/math` member `atan`. |
| `atan_f32` | `math.atan_f32(...)` | Standard `std/math` member `atan_f32`. |
| `atan2` | `math.atan2(...)` | Standard `std/math` member `atan2`. |
| `atan2_f32` | `math.atan2_f32(...)` | Standard `std/math` member `atan2_f32`. |
| `sinh` | `math.sinh(...)` | Standard `std/math` member `sinh`. |
| `sinh_f32` | `math.sinh_f32(...)` | Standard `std/math` member `sinh_f32`. |
| `cosh` | `math.cosh(...)` | Standard `std/math` member `cosh`. |
| `cosh_f32` | `math.cosh_f32(...)` | Standard `std/math` member `cosh_f32`. |
| `tanh` | `math.tanh(...)` | Standard `std/math` member `tanh`. |
| `tanh_f32` | `math.tanh_f32(...)` | Standard `std/math` member `tanh_f32`. |
| `asinh` | `math.asinh(...)` | Standard `std/math` member `asinh`. |
| `asinh_f32` | `math.asinh_f32(...)` | Standard `std/math` member `asinh_f32`. |
| `acosh` | `math.acosh(...)` | Standard `std/math` member `acosh`. |
| `acosh_f32` | `math.acosh_f32(...)` | Standard `std/math` member `acosh_f32`. |
| `atanh` | `math.atanh(...)` | Standard `std/math` member `atanh`. |
| `atanh_f32` | `math.atanh_f32(...)` | Standard `std/math` member `atanh_f32`. |
| `erf` | `math.erf(...)` | Standard `std/math` member `erf`. |
| `erf_f32` | `math.erf_f32(...)` | Standard `std/math` member `erf_f32`. |
| `erfc` | `math.erfc(...)` | Standard `std/math` member `erfc`. |
| `erfc_f32` | `math.erfc_f32(...)` | Standard `std/math` member `erfc_f32`. |
| `gamma` | `math.gamma(...)` | Standard `std/math` member `gamma`. |
| `gamma_f32` | `math.gamma_f32(...)` | Standard `std/math` member `gamma_f32`. |
| `lgamma` | `math.lgamma(...)` | Standard `std/math` member `lgamma`. |
| `lgamma_f32` | `math.lgamma_f32(...)` | Standard `std/math` member `lgamma_f32`. |
| `nextafter` | `math.nextafter(...)` | Standard `std/math` member `nextafter`. |
| `nextafter_f32` | `math.nextafter_f32(...)` | Standard `std/math` member `nextafter_f32`. |
| `ldexp` | `math.ldexp(...)` | Standard `std/math` member `ldexp`. |
| `ldexp_f32` | `math.ldexp_f32(...)` | Standard `std/math` member `ldexp_f32`. |
| `frexp` | `math.frexp(...)` | Standard `std/math` member `frexp`. |
| `frexp_f32` | `math.frexp_f32(...)` | Standard `std/math` member `frexp_f32`. |
| `pi` | `math.pi(...)` | Standard `std/math` member `pi`. |
| `tau` | `math.tau(...)` | Standard `std/math` member `tau`. |
| `e` | `math.e(...)` | Standard `std/math` member `e`. |
| `round` | `math.round(...)` | Standard `std/math` member `round`. |
| `fract` | `math.fract(...)` | Standard `std/math` member `fract`. |
| `sign` | `math.sign(...)` | Standard `std/math` member `sign`. |
| `clamp` | `math.clamp(...)` | Standard `std/math` member `clamp`. |
| `lerp` | `math.lerp(...)` | Standard `std/math` member `lerp`. |
| `fmod` | `math.fmod(...)` | Standard `std/math` member `fmod`. |
| `gcd` | `math.gcd(...)` | Standard `std/math` member `gcd`. |
| `lcm` | `math.lcm(...)` | Standard `std/math` member `lcm`. |
| `to_radians` | `math.to_radians(...)` | Standard `std/math` member `to_radians`. |
| `to_degrees` | `math.to_degrees(...)` | Standard `std/math` member `to_degrees`. |
| `is_nan` | `math.is_nan(...)` | Standard `std/math` member `is_nan`. |
| `is_inf` | `math.is_inf(...)` | Standard `std/math` member `is_inf`. |
| `is_finite` | `math.is_finite(...)` | Standard `std/math` member `is_finite`. |

## Errors, faults, and complexity

- **Errors and faults:** Domain violations produce IEEE `NaN` or `Inf` (check with `math.is_finite`).
- **Complexity:** All scalar math functions run in `O(1)` time.

## Runnable example

```prpl
use `std/math`
let h = math.hypot(3.0, 4.0)
let f = math.fma(2.0, 3.0, 4.0)
assert(h == 5.0 && f == 10.0 && math.gcd(12, 18) == 6, `math helpers return exact results`)
print(h, f)
```

Back to [Standard Library Index](index.md).
