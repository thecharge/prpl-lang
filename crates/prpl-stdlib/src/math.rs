//! Scalar operation signatures and their native and VM implementations.
use crate::catalog::{StdMemberSpec, std_m};

#[derive(Clone, Copy)]
enum Kernel {
    Unary(fn(f64) -> f64, fn(f32) -> f32),
    Binary(fn(f64, f64) -> f64, fn(f32, f32) -> f32),
    Ternary(fn(f64, f64, f64) -> f64, fn(f32, f32, f32) -> f32),
    Scale(fn(f64, i32) -> f64, fn(f32, i32) -> f32),
    Split(fn(f64) -> (f64, i32), fn(f32) -> (f32, i32)),
}

/// An entry in the shared scalar catalog.
pub struct Operation {
    /// Name before the explicit binary32 suffix.
    pub name: &'static str,
    /// Host implementation symbols, binary64 followed by binary32.
    pub symbols: [&'static str; 2],
    kernel: Kernel,
}

macro_rules! scalar_catalog {
    ($(($name:ident,$kind:ident,$wide:ident,$single:ident,$sig:literal,$doc:literal),)*)=>{
        /// Typed scalar operations in documentation order.
        pub static OPERATIONS:&[Operation]=&[$(Operation{
            name:stringify!($name),symbols:[stringify!($wide),stringify!($single)],
            kernel:Kernel::$kind(libm::$wide,libm::$single)
        },)*];
        /// All public scalar libm methods including explicit binary32 forms.
        pub const NAMES:&[&str]=&[$(stringify!($name),concat!(stringify!($name),"_f32"),)*];
        /// All public `std/math` methods including Wave B2 constants and utilities.
        pub const ALL_NAMES:&[&str]=&[$(stringify!($name),concat!(stringify!($name),"_f32"),)*
            "pi","tau","e","round","fract","sign","clamp","lerp","fmod",
            "gcd","lcm","to_radians","to_degrees","is_nan","is_inf","is_finite",
            "min","max","ln","powi",
        ];
        pub(crate) const MEMBERS:&[StdMemberSpec]=&[$(
            std_m(stringify!($name),concat!("math.",stringify!($name),$sig),$doc),
            std_m(concat!(stringify!($name),"_f32"),concat!("math.",stringify!($name),"_f32",$sig),concat!($doc," Round input and output to binary32.")),
        )*
            std_m("pi","math.pi(): float","Archimedes constant pi (3.141592653589793)."),
            std_m("tau","math.tau(): float","Full circle constant tau = 2*pi (6.283185307179586)."),
            std_m("e","math.e(): float","Euler number e (2.718281828459045)."),
            std_m("round","math.round(x: float): float","Round half away from zero."),
            std_m("fract","math.fract(x: float): float","Fractional part x - trunc(x)."),
            std_m("sign","math.sign(x: float): float","Signum returning -1.0, 0.0, or 1.0 (NaN propagates)."),
            std_m("clamp","math.clamp(x: float, lo: float, hi: float): float","Clamp x to the closed interval [lo, hi]."),
            std_m("lerp","math.lerp(a: float, b: float, t: float): float","Linear interpolation a + (b - a) * t."),
            std_m("fmod","math.fmod(x: float, y: float): float","IEEE 754 floating-point remainder."),
            std_m("gcd","math.gcd(a: int, b: int): int","Greatest common divisor of two integers."),
            std_m("lcm","math.lcm(a: int, b: int): int","Least common multiple of two integers."),
            std_m("to_radians","math.to_radians(deg: float): float","Convert degrees to radians."),
            std_m("to_degrees","math.to_degrees(rad: float): float","Convert radians to degrees."),
            std_m("is_nan","math.is_nan(x: float): bool","Return true when x is IEEE 754 NaN."),
            std_m("is_inf","math.is_inf(x: float): bool","Return true when x is positive or negative infinity."),
            std_m("is_finite","math.is_finite(x: float): bool","Return true when x is neither NaN nor infinite."),
            std_m("min","math.min(a: float, b: float): float","Return the smaller of two floats (propagating NaN)."),
            std_m("max","math.max(a: float, b: float): float","Return the larger of two floats (propagating NaN)."),
            std_m("ln","math.ln(x: float): float","Natural logarithm of x."),
            std_m("powi","math.powi(base: float, exp: int): float","Raise base to an integer exponent via binary exponentiation."),
        ];
    }
}

scalar_catalog! {
    (abs,Unary,fabs,fabsf,"(x: float): float","Absolute value."),
    (copysign,Binary,copysign,copysignf,"(x: float, y: float): float","Use the magnitude of x and the sign of y."),
    (floor,Unary,floor,floorf,"(x: float): float","Round toward negative infinity."),
    (ceil,Unary,ceil,ceilf,"(x: float): float","Round toward positive infinity."),
    (trunc,Unary,trunc,truncf,"(x: float): float","Round toward zero."),
    (round_even,Unary,roundeven,roundevenf,"(x: float): float","Round to the nearest integer with even ties."),
    (sqrt,Unary,sqrt,sqrtf,"(x: float): float","Nonnegative square root."),
    (cbrt,Unary,cbrt,cbrtf,"(x: float): float","Real cube root."),
    (hypot,Binary,hypot,hypotf,"(x: float, y: float): float","Length of the vector (x, y)."),
    (fma,Ternary,fma,fmaf,"(x: float, y: float, z: float): float","Multiply x by y and add z with one rounding."),
    (pow,Binary,pow,powf,"(x: float, y: float): float","Raise x to the power y."),
    (exp,Unary,exp,expf,"(x: float): float","Raise e to the power x."),
    (expm1,Unary,expm1,expm1f,"(x: float): float","Compute exp(x) minus one accurately near zero."),
    (exp2,Unary,exp2,exp2f,"(x: float): float","Raise two to the power x."),
    (log,Unary,log,logf,"(x: float): float","Natural logarithm."),
    (log1p,Unary,log1p,log1pf,"(x: float): float","Natural logarithm of one plus x."),
    (log2,Unary,log2,log2f,"(x: float): float","Base-two logarithm."),
    (log10,Unary,log10,log10f,"(x: float): float","Base-ten logarithm."),
    (sin,Unary,sin,sinf,"(x: float): float","Sine of an angle in radians."),
    (cos,Unary,cos,cosf,"(x: float): float","Cosine of an angle in radians."),
    (tan,Unary,tan,tanf,"(x: float): float","Tangent of an angle in radians."),
    (asin,Unary,asin,asinf,"(x: float): float","Inverse sine in radians."),
    (acos,Unary,acos,acosf,"(x: float): float","Inverse cosine in radians."),
    (atan,Unary,atan,atanf,"(x: float): float","Inverse tangent in radians."),
    (atan2,Binary,atan2,atan2f,"(y: float, x: float): float","Angle in radians given y then x."),
    (sinh,Unary,sinh,sinhf,"(x: float): float","Hyperbolic sine."),
    (cosh,Unary,cosh,coshf,"(x: float): float","Hyperbolic cosine."),
    (tanh,Unary,tanh,tanhf,"(x: float): float","Hyperbolic tangent."),
    (asinh,Unary,asinh,asinhf,"(x: float): float","Inverse hyperbolic sine."),
    (acosh,Unary,acosh,acoshf,"(x: float): float","Inverse hyperbolic cosine."),
    (atanh,Unary,atanh,atanhf,"(x: float): float","Inverse hyperbolic tangent."),
    (erf,Unary,erf,erff,"(x: float): float","Gaussian error function."),
    (erfc,Unary,erfc,erfcf,"(x: float): float","Complementary Gaussian error function."),
    (gamma,Unary,tgamma,tgammaf,"(x: float): float","Gamma function."),
    (lgamma,Unary,lgamma,lgammaf,"(x: float): float","Natural logarithm of the absolute gamma function."),
    (nextafter,Binary,nextafter,nextafterf,"(x: float, y: float): float","Next representable number from x toward y."),
    (ldexp,Scale,ldexp,ldexpf,"(x: float, exponent: int): float","Scale x by two raised to an integer exponent."),
    (frexp,Split,frexp,frexpf,"(x: float): record","Return a fraction and a base-two exponent."),
}

/// Look up the operation and whether the caller explicitly selected binary32.
pub fn lookup(name: &str) -> Option<(&'static Operation, bool)> {
    let base = name.strip_suffix("_f32");
    OPERATIONS
        .iter()
        .find(|op| op.name == base.unwrap_or(name))
        .map(|op| (op, base.is_some()))
}

/// Exact binary32 elementwise operations in the WebGPU code generator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebMath {
    /// Implements `abs_f32`.
    Absolute,
    /// Implements `copysign_f32`.
    CopySign,
    /// Implements `ceil_f32`.
    Ceiling,
    /// Implements `floor_f32`.
    Floor,
    /// Implements `trunc_f32`.
    Truncate,
    /// Implements `round_even_f32`.
    RoundEven,
    /// Implements `sqrt_f32`.
    SquareRoot,
    /// Implements `nextafter_f32`.
    NextAfter,
}

impl Operation {
    /// Number of required operands, including any exponent.
    pub const fn arity(&self) -> usize {
        match self.kernel {
            Kernel::Unary(..) | Kernel::Split(..) => 1,
            Kernel::Binary(..) | Kernel::Scale(..) => 2,
            Kernel::Ternary(..) => 3,
        }
    }

    /// Only explicitly single-precision calls can use these device kernels.
    pub fn web_math(&self, single: bool) -> Option<WebMath> {
        if !single {
            return None;
        }
        Some(match self.name {
            "abs" => WebMath::Absolute,
            "copysign" => WebMath::CopySign,
            "ceil" => WebMath::Ceiling,
            "floor" => WebMath::Floor,
            "trunc" => WebMath::Truncate,
            "round_even" => WebMath::RoundEven,
            "sqrt" => WebMath::SquareRoot,
            "nextafter" => WebMath::NextAfter,
            _ => return None,
        })
    }

    /// Whether a device lowerer exists for this precision.
    pub fn gpu_supported(&self, single: bool) -> bool {
        self.web_math(single).is_some()
    }

    /// Apply the selected kernel. Only frexp returns a separate exponent.
    pub fn evaluate(&self, single: bool, operands: [f64; 3], exponent: i32) -> (f64, Option<i32>) {
        if single {
            return self.single(operands, exponent);
        }
        let [first, second, third] = operands;
        // The direct approximation loses several low bits near the first two
        // poles. Use the signed log form while its magnitude stays small.
        if self.name == "gamma" && first.abs() <= 2.0 && first.fract() != 0.0 {
            let (log, sign) = libm::lgamma_r(first);
            if log.abs() < 2.0 {
                return (libm::exp(log) * f64::from(sign), None);
            }
        }
        match self.kernel {
            Kernel::Unary(kernel, _) => (kernel(first), None),
            Kernel::Binary(kernel, _) => (kernel(first, second), None),
            Kernel::Ternary(kernel, _) => (kernel(first, second, third), None),
            Kernel::Scale(kernel, _) => (kernel(first, exponent), None),
            Kernel::Split(kernel, _) => {
                let (fraction, power) = kernel(first);
                (fraction, Some(power))
            }
        }
    }

    fn single(&self, operands: [f64; 3], exponent: i32) -> (f64, Option<i32>) {
        // The _f32 entry point explicitly rounds each operand before arithmetic.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Explicit binary32 operand conversion"
        )]
        let [first, second, third] = operands.map(|fraction| fraction as f32);
        let result = match self.kernel {
            Kernel::Unary(_, kernel) => kernel(first),
            Kernel::Binary(_, kernel) => kernel(first, second),
            Kernel::Ternary(_, kernel) => kernel(first, second, third),
            Kernel::Scale(_, kernel) => kernel(first, exponent),
            Kernel::Split(_, kernel) => {
                let (fraction, power) = kernel(first);
                return (f64::from(fraction), Some(power));
            }
        };
        (f64::from(result), None)
    }
}
