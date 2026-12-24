# Compressed rows and conjugate gradients for 24.28–30

## Contract before measurement

The first import of `std/sparse` failed with E002. Support the hosted VM, C11, optimized C11, LLVM and browser VM.
Use binary64 values and zero-based integer indices. Reject on GPU and microcontroller targets.
Keep row and column counts between one and 1,048,576. Bound input entries at 1,048,576.

* [csr(rows,cols,row,col,data)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.sparse.csr_array.html)
  accepts three lists of equal length. Sort by row, column and original position. Sum duplicate coordinates in input order.
  Keep explicit zeros after cancellation. Return rows, cols, indptr, indices and data.
  Allow empty rows and empty data. Allocate a sortable tuple buffer plus the output lists.
* `matvec(matrix,vector)` validates every row pointer and column, including after field assignments.
  Check strictly increasing columns in each row. Reject mismatched shapes, nonfinite data and nonfinite arithmetic.
  Return one number per row with positive zero for empty rows.
  Compare integer fixtures exactly. Bound relative and absolute errors at 5e−13 for the general fixture.
* [cg(matrix,b,rtol,maxiter)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.sparse.linalg.cg.html)
  starts at zero with a diagonal preconditioner. Check symmetry and a positive diagonal first.
  A nonpositive search curvature signals breakdown. These checks cannot certify positive definiteness.
  Return solution, iterations and residual. Recompute the Euclidean residual before reporting success.
  Stop when the residual is at most rtol times the Euclidean length of b. Return zero immediately for zero b.
  Reject tolerances outside (0,1) and exhausted iteration counts. Limit work to 67,108,864 row and entry visits per pass.
  Limit maxiter to 65,536. Estimate work from maxiter times rows plus entries in each iteration.
  Check the true residual independently with 1e−12 relative tolerance on the tridiagonal fixture.
  Use at most six vectors beyond the private matrix, target and returned solution.

No operation creates a dense matrix. Verify a sparse rectangular matrix whose dense representation would exceed 32 GiB.
Check the reference with SciPy 1.15.3 and NumPy 2.2.6. Reject malformed descriptors before multiplying or iterating.

## Results

Run `uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py target/debug/prpl -v Sparse`.
All five replay tests and eight reference checks passed. The native dependency checks passed for all eight numerical modules.
Each engine rejected 29 [invalid expressions](../../../tests/language/sparse.json) and accepted the repair.
The [lesson](../../../tests/language/modules/sparse.prpl) combined weights 2 and 3 into one entry.
The diagonal solve returned [2,3] after one step with zero residual.

The [fixture](../../../tests/language/sparse.prpl) produced 19 lines after adding the explicit [0,8] product.
All three numerical, browser and sanitizer checks passed again.
A 65,537 by 65,538 matrix returned zero at the first row and one at the last.
The 64-row tridiagonal system converged in 21 iterations with measured residual 1.478916370477846e−11.
The [independent calculation](../../../tests/hooks/test_science.py) checked the solution, iteration count and residual against SciPy.
The microcontroller build returned E015 and GPU calls returned E022.

| Input | SHA-256 |
| --- | --- |
| Cases | `4b70eed2942f520c57def266f26fcf45a2791ec1bc85c1ce43820e9d766925ad` |
| Rejections | `ae18be161de290130b62e021bebfd2cfc79c86ffb51b0875e0b017d97a40e22a` |
| Lesson | `affbc5a8f0549957bea95b7b4494222e254e252d3e5bf05a61f48ca2e52aa6b2` |
