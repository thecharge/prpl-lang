# Gang of Four Design Patterns in PRPL

This directory contains all 23 classic Gang of Four design patterns as standalone PRPL Level 2 packages.

Each package includes a `pkg.toml`, an idiomatic `main.prpl`, and automated tests.

Run any pattern with `prpl check`, `prpl test`, or `prpl run --vm`.

## Creational Patterns (5)

| # | Pattern | Package | Key PRPL Idioms |
| --- | --- | --- | --- |
| 01 | Factory Method | [`01_factory_method`](./01_factory_method/main.prpl) | Tagged `enum`, `T or E`, creator functions |
| 02 | Abstract Factory | [`02_abstract_factory`](./02_abstract_factory/main.prpl) | Tagged `ThemeFactory`, structural widget records |
| 03 | Builder | [`03_builder`](./03_builder/main.prpl) | Record spread `{ ...d, k: v }`, `\|>`, `BuildError` |
| 04 | Prototype | [`04_prototype`](./04_prototype/main.prpl) | Structural cloning with spread, `Board<Unit>` registry |
| 05 | Singleton | [`05_singleton`](./05_singleton/main.prpl) | Explicit `Board<T>`, `board.get_or_make` single-flight init |

## Structural Patterns (7)

| # | Pattern | Package | Key PRPL Idioms |
| --- | --- | --- | --- |
| 06 | Adapter | [`06_adapter`](./06_adapter/main.prpl) | Exact integer conversion, structural width subtyping |
| 07 | Bridge | [`07_bridge`](./07_bridge/main.prpl) | Decoupled `DeviceKind` drivers, immutable `\|>` controls |
| 08 | Composite | [`08_composite`](./08_composite/main.prpl) | Zero-GC flat node arena, recursive `NodeKind` enum |
| 09 | Decorator | [`09_decorator`](./09_decorator/main.prpl) | Compile-time `@decorator` macros, higher-order function wrappers |
| 10 | Facade | [`10_facade`](./10_facade/main.prpl) | Subsystem orchestration, `or return` typed error propagation |
| 11 | Flyweight | [`11_flyweight`](./11_flyweight/main.prpl) | Shared intrinsic state in `Board<T>`, lightweight extrinsic coords |
| 12 | Proxy | [`12_proxy`](./12_proxy/main.prpl) | Role-based access enum, `Board<int>` single-flight cache |

## Behavioral Patterns (11)

| # | Pattern | Package | Key PRPL Idioms |
| --- | --- | --- | --- |
| 13 | Chain of Responsibility | [`13_chain_of_responsibility`](./13_chain_of_responsibility/main.prpl) | Ordered handler records, typed `Decision` enum |
| 14 | Command | [`14_command`](./14_command/main.prpl) | Immutable `EditCmd` log, deterministic replay, slice undo |
| 15 | Interpreter | [`15_interpreter`](./15_interpreter/main.prpl) | Flat AST arena, `Board<int>` environment, `or return` |
| 16 | Iterator | [`16_iterator`](./16_iterator/main.prpl) | Lazy `yield` generators, `filter`/`map`/`take`/`collect` pipelines |
| 17 | Mediator | [`17_mediator`](./17_mediator/main.prpl) | Central router with `Board<text>` status and `Ring<int>` audit |
| 18 | Memento | [`18_memento`](./18_memento/main.prpl) | Immutable `Editor` snapshots, caretaker stack, `MementoError` |
| 19 | Observer | [`19_observer`](./19_observer/main.prpl) | Tagged `Subscriber` dispatch, `Board<int>` delivery counters |
| 20 | State | [`20_state`](./20_state/main.prpl) | Exhaustive `OrderState`/`OrderEvent` FSM, `StateError` |
| 21 | Strategy | [`21_strategy`](./21_strategy/main.prpl) | First-class `fn(Parcel): int` policies, inline lambdas |
| 22 | Template Method | [`22_template_method`](./22_template_method/main.prpl) | Invariant pipeline skeleton, pluggable hook functions |
| 23 | Visitor | [`23_visitor`](./23_visitor/main.prpl) | Exhaustive `DocNode` visitors, higher-order traversal |
