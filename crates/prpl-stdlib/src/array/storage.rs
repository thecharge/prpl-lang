//! Borrow compatible host storage, or copy a list explicitly.
use super::{ArrayError, DType, Layout};
use std::borrow::Cow;

mod sealed {
    pub trait Scalar {}
}

/// A native scalar with a fixed memory representation.
pub trait Element: Copy + sealed::Scalar {
    /// Logical type of each element in the host buffer.
    const DTYPE: DType;
}

macro_rules! scalars {
    ($($t:ty => $kind:ident),* $(,)?) => {$(
        impl sealed::Scalar for $t {}
        impl Element for $t {
            const DTYPE: DType = DType::$kind;
        }
    )*};
}

scalars!(
    bool => Bool, i8 => I8, i16 => I16, i32 => I32, i64 => I64,
    u8 => U8, u16 => U16, u32 => U32, u64 => U64,
    f32 => F32, f64 => F64, [f32; 2] => C64, [f64; 2] => C128,
);

/// Whether conversion reused the source elements.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transfer {
    /// A separate allocation owns the logical elements.
    Copied,
    /// The view borrows the same backing allocation.
    Shared,
}

/// An immutable host owner or view. Metadata is independent of the source.
#[derive(Debug)]
pub struct Array<'a, T: Element> {
    owner: Cow<'a, [T]>,
    layout: Layout,
}

impl<'a, T: Element> Array<'a, T> {
    /// Explicit conversion detaches from the original list.
    pub fn from_list(input: &[T], shape: &[usize]) -> Result<Array<'static, T>, ArrayError> {
        let layout = Layout::dense(T::DTYPE, input.len(), shape)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(input.len())
            .map_err(|_| ArrayError::Capacity)?;
        output.extend_from_slice(input);
        Ok(Array {
            owner: Cow::Owned(output),
            layout,
        })
    }

    /// Borrow an aligned slice in row order without copying its elements.
    pub fn asarray(input: &'a [T], shape: &[usize]) -> Result<Self, ArrayError> {
        let layout = Layout::dense(T::DTYPE, input.len(), shape)?;
        Ok(Self {
            owner: Cow::Borrowed(input),
            layout,
        })
    }

    /// Create a checked immutable view relative to the allocation base.
    pub fn view(
        &self,
        offset: i64,
        shape: &[usize],
        strides: &[i64],
    ) -> Result<Array<'_, T>, ArrayError> {
        let layout = Layout::checked(T::DTYPE, self.owner.len(), offset, shape, strides)?;
        Ok(Array {
            owner: Cow::Borrowed(&self.owner),
            layout,
        })
    }

    /// Report whether the current conversion reused storage.
    pub const fn transfer(&self) -> Transfer {
        match self.owner {
            Cow::Borrowed(_) => Transfer::Shared,
            Cow::Owned(_) => Transfer::Copied,
        }
    }

    /// Physical allocation. Use the layout to address logical elements.
    pub fn storage(&self) -> &[T] {
        &self.owner
    }

    /// Validated byte addresses and logical dimensions.
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Read one logical position.
    pub fn get(&self, indices: &[usize]) -> Result<&T, ArrayError> {
        self.owner
            .get(self.layout.index(indices)?)
            .ok_or(ArrayError::Bounds)
    }

    /// Iterate in logical row order independent of physical layout.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> + '_ {
        (0..self.layout.count())
            .map(|i| &self.owner[self.layout.flat_index(i).expect("validated array position")])
    }

    /// Exchange two axes without moving any element.
    pub fn transpose(&self, a: usize, b: usize) -> Result<Array<'_, T>, ArrayError> {
        self.borrow(self.layout.transpose(a, b))
    }

    /// Reverse one axis without moving any element.
    pub fn reverse(&self, axis: usize) -> Result<Array<'_, T>, ArrayError> {
        self.borrow(self.layout.reverse(axis))
    }

    /// Align trailing axes. A repeated address has a zero stride.
    pub fn broadcast_to(&self, shape: &[usize]) -> Result<Array<'_, T>, ArrayError> {
        self.borrow(self.layout.broadcast_to(shape))
    }

    fn borrow(&self, layout: Result<Layout, ArrayError>) -> Result<Array<'_, T>, ArrayError> {
        Ok(Array {
            owner: Cow::Borrowed(&self.owner),
            layout: layout?,
        })
    }
}

/// A unique borrow with no repeated destination. Shared owners cannot produce one.
#[derive(Debug)]
pub struct WriteView<'a, T: Element> {
    owner: &'a mut [T],
    layout: Layout,
}

impl<'a, T: Element> WriteView<'a, T> {
    /// Check all addresses and disjointness before permitting a single write.
    pub fn new(
        owner: &'a mut [T],
        offset: i64,
        shape: &[usize],
        strides: &[i64],
    ) -> Result<Self, ArrayError> {
        let layout = Layout::checked(T::DTYPE, owner.len(), offset, shape, strides)?;
        layout.unique()?;
        Ok(Self { owner, layout })
    }

    /// Store one checked element.
    pub fn set(&mut self, indices: &[usize], value: T) -> Result<(), ArrayError> {
        let slot = self.layout.index(indices)?;
        self.owner[slot] = value;
        Ok(())
    }

    /// Copy an entire logical array, preserving padding in the destination.
    pub fn assign(&mut self, input: &Array<'_, T>) -> Result<(), ArrayError> {
        if self.layout.shape() != input.layout.shape() {
            return Err(ArrayError::Shape);
        }
        for (i, &v) in input.iter().enumerate() {
            let slot = self.layout.flat_index(i).expect("validated array position");
            self.owner[slot] = v;
        }
        Ok(())
    }
}
