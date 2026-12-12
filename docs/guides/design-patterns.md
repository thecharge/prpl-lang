# All 23 GoF Design Patterns in PRPL

`doc_gen_e2e` generates this guide after testing every package in both C11 and VM.
Each pattern lives in its own standalone package under `examples/patterns/` with tests.

| # | Category | Package | Summary | Verified Output |
| :--- | :--- | :--- | :--- | :--- |
| 01 | Creational | `examples/patterns/01_factory_method` | Factory Method pattern using tagged enums and smart creator functions. | `factory_method: road=18000c sea=6750c air=6200c` |
| 02 | Creational | `examples/patterns/02_abstract_factory` | Abstract Factory pattern building matched UI widget families via record factories. | `[light:Setup] btn=(Confirm@#FFFFFF) chk=([x] Accept terms@#2563EB)` |
| 03 | Creational | `examples/patterns/03_builder` | Builder pattern using immutable record spread, pipelines, and final validation. | `builder: POST https://api.example.com:8443/v1/orders timeout=2500ms retries=3` |
| 04 | Creational | `examples/patterns/04_prototype` | Prototype pattern cloning typed unit templates with structural record spread. | `prototype: orig_hp=60 clone=scout-01(75) heavy=titan-01(280)` |
| 05 | Creational | `examples/patterns/05_singleton` | Singleton pattern using MVCC Board single-flight initialization without hidden globals. | `singleton: first_token=101 second_token=101 env=production` |
| 06 | Structural | `examples/patterns/06_adapter` | Adapter pattern translating legacy imperial telemetry into structural metric records. | `adapter: BLR-1:100.0C (101kPa) / FRZ-2:0.0C (68kPa)` |
| 07 | Structural | `examples/patterns/07_bridge` | Bridge pattern separating remote control abstractions from device implementation drivers. | `bridge: TV(on=true, vol=20, ch=12) / Radio(on=true, vol=0, ch=1)` |
| 08 | Structural | `examples/patterns/08_composite` | Composite pattern modeling uniform recursive file trees with tagged enums. | `composite: files=4 total_bytes=1120` |
| 09 | Structural | `examples/patterns/09_decorator` | Decorator pattern combining PRPL @decorator macros with composable function wrappers. | `decorator: checkout=2450c banner=[ALERT] DISK NEAR CAPACITY` |
| 10 | Structural | `examples/patterns/10_facade` | Facade pattern unifying inventory, billing, and shipping subsystems behind one entry point. | `facade: ok: TRK-KB9-2 charged=9500c / rejected: out of stock (avail=5)` |
| 11 | Structural | `examples/patterns/11_flyweight` | Flyweight pattern sharing intrinsic tree species data on an MVCC Board. | `flyweight: count=4 sample=[oak(green)@(1,2), oak(green)@(3,4), pine(emerald)@(5,6)]` |
| 12 | Structural | `examples/patterns/12_proxy` | Proxy pattern combining role-based access control and MVCC Board caching. | `proxy: first=707 cached=707 guest=-1` |
| 13 | Behavioral | `examples/patterns/13_chain_of_responsibility` | Chain of Responsibility pattern routing expense approvals across tiered handlers. | `chain: approved by TeamLead ($180) / approved by Director ($3200) / rejected (exceeds all approval limits)` |
| 14 | Behavioral | `examples/patterns/14_command` | Command pattern encapsulating text edits as replayable, undoable tagged enums. | `command: current='HELLO PRPL' undone='hello prpl' ops=4` |
| 15 | Behavioral | `examples/patterns/15_interpreter` | Interpreter pattern evaluating arithmetic AST expressions over a Board environment. | `interpreter: (x + 4) * (y - 2) with x=6, y=9 => 70` |
| 16 | Behavioral | `examples/patterns/16_iterator` | Iterator pattern using lazy PRPL yield generators and composable stream pipelines. | `iterator: squares=[1, 16, 49] even_fibs=[0, 2, 8, 34]` |
| 17 | Behavioral | `examples/patterns/17_mediator` | Mediator pattern routing peer chat messages through Board status and Ring history. | `mediator: delivered=["alice->bob: deploy ready"] audit_slots=[2]` |
| 18 | Behavioral | `examples/patterns/18_memento` | Memento pattern capturing and restoring immutable editor snapshots via a caretaker. | `memento: latest='alpha + beta + typo' restored='alpha + beta@12'` |
| 19 | Behavioral | `examples/patterns/19_observer` | Observer pattern broadcasting market price events to subscribers backed by Board state. | `observer: tick1=["audit: PRPL=1200c", "risk: ok"] tick2=["audit: PRPL=1650c", "risk: ALERT PRPL>=1500c"] risk_alerts=1` |
| 20 | Behavioral | `examples/patterns/20_state` | State pattern modeling an exhaustive order fulfillment finite state machine. | `state: final=Delivered(TRK-77) bad=error(draft requires pay or cancel)` |
| 21 | Behavioral | `examples/patterns/21_strategy` | Strategy pattern swapping shipping rate calculators via first-class PRPL functions. | `strategy: standard=2500c express=5280c promo=600c` |
| 22 | Behavioral | `examples/patterns/22_template_method` | Template Method pattern fixing an export pipeline skeleton with pluggable hook functions. | `template_method: csv=[items=ALPHA;BETA;GAMMA] md=[- alpha / beta / gamma] count=3` |
| 23 | Behavioral | `examples/patterns/23_visitor` | Visitor pattern applying independent word-count and HTML visitors over document nodes. | `visitor: words=10 html=<h1>PRPL Guide</h1><p>Zero GC systems safety</p><pre data-lang="prpl">let x = 42</pre>` |
