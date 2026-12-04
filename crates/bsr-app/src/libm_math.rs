//! Feature `libm-math`: the float functions LLVM calls for Rust's f32 / f64 methods, defined from the libm crate so the
//! linker resolves the engine's calls to these instead of the C runtime's. wasm32's std uses the same libm, so the app
//! then computes what the page computes.

macro_rules! unary {
    ($($name:ident: $t:ty),* $(,)?) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $name(x: $t) -> $t {
                libm::$name(x)
            }
        )*
    };
}

macro_rules! binary {
    ($($name:ident: $t:ty),* $(,)?) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $name(x: $t, y: $t) -> $t {
                libm::$name(x, y)
            }
        )*
    };
}

unary!(
    sinf: f32, cosf: f32, tanf: f32, asinf: f32, acosf: f32, atanf: f32, sinhf: f32, coshf: f32, tanhf: f32,
    expf: f32, exp2f: f32, expm1f: f32, logf: f32, log2f: f32, log10f: f32, log1pf: f32, cbrtf: f32,
    sin: f64, cos: f64, tan: f64, asin: f64, acos: f64, atan: f64, sinh: f64, cosh: f64, tanh: f64,
    exp: f64, exp2: f64, expm1: f64, log: f64, log2: f64, log10: f64, log1p: f64, cbrt: f64,
);

binary!(atan2f: f32, powf: f32, hypotf: f32, fmodf: f32, atan2: f64, pow: f64, hypot: f64, fmod: f64);

/// Whether the overrides are the ones linked (a call through the C ABI symbol by name).
pub(crate) fn check() -> bool {
    extern "C" {
        #[link_name = "sinf"]
        fn c_sinf(x: f32) -> f32;
    }
    let x = 1.234_567_f32;
    // SAFETY: sinf has the C signature declared
    unsafe { c_sinf(x) }.to_bits() == libm::sinf(x).to_bits()
}
