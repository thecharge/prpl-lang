# Spatial queries and image processing for 24.31–34

## Contract before measurement

The first imports of `std/spatial` and `std/ndimage` failed with E002.
Use nonempty rectangular lists of finite binary64 rows. Bound both axes at 65,536 and total cells at 1,048,576.
Allocate private row-major inputs. Preserve caller order and never mutate the original lists.
Reject malformed shapes and excessive work with F009. Reject nonfinite results with F002.
Check the VM, both native C11 modes, LLVM and Chromium. Reject MCU and GPU calls.

* [cdist](https://docs.scipy.org/doc/scipy/reference/generated/scipy.spatial.distance.cdist.html)
  receives two point sets with equal dimension up to 256. Compute Euclidean distances in blocks of 16 by 16.
  Use scaled sums of squares. Cap the result at 1,048,576 cells.
* [kdtree](https://docs.scipy.org/doc/scipy/reference/generated/scipy.spatial.KDTree.query.html)
  receives points and query rows with the same dimension limits. Return indices and distances in query order.
  Rotate the splitting dimension at each median. Store original row indices and compare coordinate ties by index.
  Search both sides on equal bounds. Choose the smallest original index for tied distances.
  Test duplicate points and compare every neighbor to exhaustive search in low and high dimensions.
  Bound worst-case visits for either operation at 67,108,864 coordinate pairs.
* [gaussian_filter](https://docs.scipy.org/doc/scipy/reference/generated/scipy.ndimage.gaussian_filter.html)
  receives an image, sigma and mode. Support reflect, mirror, nearest, wrap and constant zero padding.
  Apply normalized separable filters vertically then horizontally. Round four times sigma to the nearest radius with ties up.
  Allow zero sigma for an identity copy. Limit sigma to 64 and total tap visits to 67,108,864.
  Store one intermediate image and one kernel. Check constant images, impulses at edges and singleton axes.
* [label](https://docs.scipy.org/doc/scipy/reference/generated/scipy.ndimage.label.html)
  takes a numeric image and connectivity of four or eight. Zero denotes background.
  Number connected components from one by first appearance in row order. Return labels and count.
  Use a bounded queue and mark each cell upon entry. Check diagonals, isolated islands and a large connected area.

Compare with NumPy 2.2.6 and SciPy 1.15.3.
Check exact indices, counts and labels. Allow absolute and relative tolerances of 5e−13 for distances and filtered values.
Check scaled extremes separately.

## Results

Run `uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py target/debug/prpl -v Spatial Images`.
All ten [replay checks](../../../tests/hooks/test_science.py) and eight built-in reference checks passed.
Both modules rejected MCU and GPU calls with E015 and E022 respectively.
The [provider checks](../../../tests/hooks/test_science_providers.py) passed for ten modules on Linux.
GCC ASan and UBSan completed both cases.

* Each engine returned 27 [spatial outputs](../../../tests/language/spatial.prpl) and rejected 14 [bad calls](../../../tests/language/spatial.json).
  Every nearest index matched exhaustive search. The 35 by 19 fixtures exercised partial blocks at dimensions 2, 17 and 64.
  The (3,4) example returned 5. The query at 3 found index 1 at distance 1.
  Scaled distances matched 5e200 and 5e−200 within relative tolerance.
  The tree found an exact duplicate even when another distance overflowed.
* Each engine returned 45 [image outputs](../../../tests/language/ndimage.prpl) and rejected 15 [bad calls](../../../tests/language/ndimage.json).
  All 25 smoothing comparisons passed. The reflected constant stayed at 3 within tolerance.
  Diagonal contact yielded two components with four neighbors and one with eight.
  The 257 by 257 filled image had one component and label one at the last pixel.

| Input | SHA-256 |
| --- | --- |
| Spatial | `fe96f398dc082e5e4b99b683374a3e79c0cd86169b8b8a838a4ab15e22691720` |
| Spatial failures | `e553a76c7ea5b441f2200d34a9f0cc1ec937d4b8c24e848d9a9b7a3c29b1e86f` |
| Images | `d28bda3589f87096a38fac981267037e0907914f1f859ec0b5c18664a987c7ec` |
| Image failures | `4dadd6790e186cf040ec704dfb3ce69d1807290480d5f968c514becbec13c4bb` |
