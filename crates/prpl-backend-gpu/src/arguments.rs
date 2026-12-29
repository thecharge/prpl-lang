//! Shared explicit launch arguments for the 64-bit CUDA and HIP module APIs.
use crate::GpuKernelKind;

/// Device addresses carry no host ownership. Validate their ranges before launch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Parameter {
    /// Number of active elements.
    Count,
    /// Single precision SAXPY multiplier.
    Factor,
    /// Read-only array address.
    Input,
    /// Destination array address.
    Output,
}

impl Parameter {
    /// Size and natural alignment of one argument, in bytes.
    pub const fn size(self) -> usize {
        match self {
            Self::Count | Self::Factor => 4,
            Self::Input | Self::Output => 8,
        }
    }

    pub(crate) const fn ptx(self, integer: bool) -> &'static str {
        match self {
            Self::Count => ".param .u32 n",
            Self::Factor => ".param .f32 a",
            Self::Input if integer => ".param .u64 in_ptr",
            Self::Output if integer => ".param .u64 out_ptr",
            Self::Input => ".param .u64 x_ptr",
            Self::Output => ".param .u64 y_ptr",
        }
    }

    pub(crate) const fn hip(self, integer: bool) -> &'static str {
        match self {
            Self::Count => "unsigned n",
            Self::Factor => "float a",
            Self::Input if integer => "const long long *__restrict__ x",
            Self::Output if integer => "long long *__restrict__ y",
            Self::Input => "const float *__restrict__ x",
            Self::Output => "float *__restrict__ y",
        }
    }
}

/// Packed little-endian module arguments with zeroed ABI padding.
#[derive(Debug, Eq, PartialEq)]
#[repr(C, align(8))]
pub struct LaunchArguments {
    storage: [u8; 24],
    used: usize,
}

impl LaunchArguments {
    /// The HIP and CUDA module launch APIs can consume this aligned buffer.
    pub fn bytes(&self) -> &[u8] {
        &self.storage[..self.used]
    }
}

impl GpuKernelKind {
    /// Argument order for both module ABIs.
    pub const fn parameters(&self) -> &'static [Parameter] {
        use Parameter::{Count, Factor, Input, Output};
        match self {
            Self::WebMath(_) => &[Input, Output],
            Self::AffineI64 { .. } => &[Input, Output, Count],
            Self::SaxpyF32 => &[Count, Factor, Input, Output],
            Self::BinaryArrayF32 { .. } | Self::ReduceSumF32 | Self::WarpReduceSumF32 => {
                &[Count, Input, Output]
            }
        }
    }

    pub(crate) fn declaration(&self, render: fn(Parameter, bool) -> &'static str) -> String {
        let integer = matches!(self, Self::AffineI64 { .. });
        self.parameters()
            .iter()
            .map(|&field| render(field, integer))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Check the scalar signature, address alignment, address overflow and disjointness.
    /// The allocator remains responsible for ensuring the storage actually exists.
    pub fn bind(&self, n: u32, a: Option<f32>, x: u64, y: u64) -> Result<LaunchArguments, String> {
        if matches!(self, Self::WebMath(_)) {
            return Err(prpl_diag::error_text!(gpu_math_wgsl).to_owned());
        }
        let stride = if matches!(self, Self::AffineI64 { .. }) {
            8
        } else {
            4
        };
        let len = u64::from(n) * stride;
        if a.is_some() != matches!(self, Self::SaxpyF32)
            || [x, y]
                .iter()
                .any(|&p| p % stride != 0 || p.checked_add(len).is_none() || (n > 0 && p == 0))
            || x.abs_diff(y) < len
        {
            return Err(prpl_diag::error_text!(gpu_arguments).to_owned());
        }
        let mut storage = [0; 24];
        let mut pos = 0_usize;
        for &param in self.parameters() {
            pos = pos.next_multiple_of(param.size());
            let bytes = &mut storage[pos..pos + param.size()];
            match param {
                Parameter::Count => bytes.copy_from_slice(&n.to_le_bytes()),
                Parameter::Factor => bytes.copy_from_slice(&a.unwrap_or_default().to_le_bytes()),
                Parameter::Input => bytes.copy_from_slice(&x.to_le_bytes()),
                Parameter::Output => bytes.copy_from_slice(&y.to_le_bytes()),
            }
            pos += param.size();
        }
        Ok(LaunchArguments { storage, used: pos })
    }
}
