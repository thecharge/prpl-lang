# Rebuild a native workspace

Open the payments workspace in `examples/21_payments_workspace`.
Create the lockfile and compile the application.

```sh
prpl lock --offline .
prpl build --frozen --offline app/main.prpl -o payment
./payment
```

You can also build from the application directory.

```sh
cd app
prpl build --frozen --offline main.prpl -o ../payment
cd ..
```

Both commands use the workspace lockfile.
The second build reuses all six objects.

Change the starting score from 5 to 6 in `risk/lib.prpl`.
Refresh the lockfile after editing the dependency.

```sh
prpl lock --offline .
prpl build --frozen --offline --otel file --otel-out build.jsonl app/main.prpl -o payment
./payment
```

The settlement now reports `score=66`.
Read `app/build.jsonl` to see which functions changed.

| Function | Build result |
| --- | --- |
| `__m1__risk_score` | Compiled |
| `__m2__net_settlement` | Reused |
