# Optimization and root finding for 24.19–23

## Contract before measurement

The first import of `std/optimize` failed with E002.
Use finite binary64 inputs, named PRPL functions and capturing callbacks.
Every call accepts a tolerance between 1e−12 and 0.1 inclusive and a limit of 1 through 1,024 iterations.
Reject bad shapes, invalid brackets and inconsistent bounds with F009.
Use F002 for nonfinite arithmetic, unsuitable callback output or an exhausted iteration budget.
Preserve exceptions raised by user functions. Record actual completed iterations and callback evaluations.

* [brentq](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.brentq.html)
  receives f(x), left and right before the controls. Accept endpoint roots.
  Preserve a sign change while trying inverse quadratic interpolation, secants and bisection.
  Return root, value, iterations and evaluations. Stop on exact zero or bracket width within scaled tolerance.
  Check x²−2, a flat crossing and a transcendental equation. Reject reversed and same-sign brackets.
* [minimize](https://docs.scipy.org/doc/scipy/reference/optimize.minimize-lbfgsb.html)
  receives an objective, gradient, starting vector, lower bounds and upper bounds before the controls.
  Keep five pairs of displacements and gradient changes for the limited-memory BFGS model.
  Follow the projected steepest descent path to a generalized Cauchy point.
  Solve for a reduced step on free coordinates. Use feasible backtracking and skip updates with poor curvature.
  Stop at the projected gradient infinity norm. Report solution, value, gradient, optimality, iterations and evaluations.
  Verify an active upper bound, a fixed coordinate, a coupled quadratic and the Rosenbrock valley.
* [least_squares](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.least_squares.html)
  takes a residual function and starting vector. Estimate the Jacobian by centered differences.
  Use a damped Gauss–Newton step with a trust radius. Check predicted against actual reduction before accepting.
  Stop at the infinity norm of the gradient of half the squared residual.
* [curve_fit](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.curve_fit.html)
  takes model(x,parameters), samples, observations and starting parameters. Share the least-squares method.
  Recover the slope and intercept of a straight line and fit a nonlinear decay.
* [root](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.root.html)
  takes a vector residual function and starting vector. Use the same trust-region model with a square Jacobian.
  Check residuals directly. A stationary point with nonzero residual cannot pass.
  Verify coupled linear and nonlinear equations and a limit failure.

Allow 1 through 32 parameters and 1 through 256 residuals. Use bounded dense workspaces for the small models.
The three residual methods return solution, residuals, cost, optimality, iterations and evaluations.
Use SciPy 1.15.3 and NumPy 2.2.6. Compare known solutions within 1e−6 and scalar roots within 1e−9.
Check termination against the requested tolerance. Replay the hosted VM, C11, optimized C11, LLVM and Chromium.
Run generated C under ASan and UBSan. Check error recovery and reject GPU and MCU calls.

## Results

Run `uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py target/debug/prpl -v Optimization`.
All five [replay checks](../../../tests/hooks/test_science.py) passed. Every engine produced 72 [outputs](../../../tests/language/optimize.prpl).
Each rejected 26 [invalid calls](../../../tests/language/optimize.json) and accepted the repair. MCU and GPU calls returned E015 and E022.
Generated C passed ASan and UBSan. All twelve modules passed the native dependency checks.

* The VM returned 1.4142135623730951 for the positive square root of two after seven refinements.
  The flat crossing at 0.2 took 88 refinements. An endpoint root took two evaluations with zero refinements.
* The upper-bound solution was 2 with gradient −2 and projected gradient zero.
  The fixed coordinate stayed zero. The Rosenbrock run took 39 steps and 104 objective and gradient calls combined.
  Each parameter differed from one by less than 1e−12. Five curvature pairs feed a dense model of at most 32² entries.
* Least squares returned 2 with residuals [1,−1] and cost 1. Both coupled systems recovered [2,1].
  A constant nonzero residual failed the root check. The straight line recovered [2,1] and the decay recovered [2.5,0.7].
  The native workspace reserves 32 by 256 derivative entries and two 32 by 32 matrices plus vectors.
  These limits cover solver scratch. Callback inputs and user code can allocate more.

| Input | SHA-256 |
| --- | --- |
| Cases | `c4f4339747443cd4b4d3320642c40aad71082b88609cd95eff45ac9e9e63d2a9` |
| Rejections | `ea7f931f6f2bce2cc6773dee4f80da576847fe6fe57a0e50ae3ec04f6b9d7e46` |
| Lesson | `7a33dd2b6c8c6ac71ea649962a3b755a9f20f6f0f1e59db2a68c4ac49d80f5c9` |
