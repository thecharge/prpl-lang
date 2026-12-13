# Exact benchmark inputs and commands

[Results](comparisons.md) · [Timing samples](timings.csv) · [Semantic inputs](probes.csv)

This appendix preserves the temporary review fixtures as text. No harness was added to the product.
Use a scratch directory with the [identified tools](benchmarks.md#sha-256-identities) on PATH.
Start with warm compiler dependencies for repeated builds. Set separate writable PRPL, Zig and Go caches.
Keep the PRPL filenames separate from a package. A manifest can change feature levels.

## Compute and compiler comparisons

Use the following build commands. Each input program uses the first argument’s ASCII length.
Pass the letter x repeated 2, 9, 20 or 1,000 times. The expected answers appear in the [results](comparisons.md).
For the VM, use the separator shown here before the input.

```bash
prpl build math.prpl -o math
gcc -O3 math.c -o C
rustc -O math.rs -o Rust
go build -o Go math.go
zig build-exe -O ReleaseFast math.zig -femit-bin=Zig
./math xx
prpl run --vm math.prpl -- xx
python3 math.py xx
node math.js xx
```

For build comparisons replace math with edited in the source filename.
Use editPRPL, editC, editRust, editGo and editZig as destinations.
Rewrite identical contents before every unchanged build. For changed builds use 48271 plus the round number.
Run each new binary with ten copies of x and compare the checksum outside the timer.

### math.prpl

```prpl
fn fib(n: int): int {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fn main(args: text[]) {
    let n = len(args[0])
    if n < 10 {
        print(fib(n + 23))
        return
    }
    let mut x = 1
    let mut hits = 0
    for i in 0..(n * 10000) {
        x = (x * 48271) % 2147483647
        if x % 7 == 0 {
            hits += 1
        }
    }
    print(x + hits)
}
```

### math.c

```c
#include <stdio.h>
#include <string.h>
#include <stdint.h>
static int64_t fib(int64_t n){return n<2?n:fib(n-1)+fib(n-2);}
int main(int argc,char **argv){
  int64_t n=strlen(argv[1]),x=1,hits=0;
  if(n<10){printf("%lld\n",(long long)fib(n+23));return 0;}
  for(int64_t i=0;i<n*10000;i++){x=x*48271%2147483647;if(x%7==0) hits++;}
  printf("%lld\n",(long long)(x+hits));
}
```

### math.rs

```rust
fn fib(n:i64)->i64 {if n<2 {n} else {fib(n-1)+fib(n-2)}}
fn main(){
 let n=std::env::args().nth(1).unwrap().len() as i64;
 if n<10 {println!("{}",fib(n+23));return}
 let (mut x,mut hits)=(1i64,0i64);
 for _ in 0..n*10000 {x=x*48271%2147483647;if x%7==0 {hits+=1}}
 println!("{}",x+hits);
}
```

### math.zig

```zig
const std = @import("std");
fn fib(n: i64) i64 {
    return if (n < 2) n else fib(n - 1) + fib(n - 2);
}
pub fn main() !void {
    var args = std.process.args();
    _ = args.skip();
    const n: i64 = @intCast(args.next().?.len);
    const out = std.io.getStdOut().writer();
    if (n < 10) return out.print("{d}\n", .{fib(n + 23)});
    var x: i64 = 1;
    var hits: i64 = 0;
    var i: i64 = 0;
    while (i < n * 10000) : (i += 1) {
        x = @rem(x * 48271, 2147483647);
        if (@rem(x, 7) == 0) hits += 1;
    }
    try out.print("{d}\n", .{x + hits});
}
```

### math.go

```go
package main
import("fmt";"os")
func fib(n int64)int64{if n<2{return n};return fib(n-1)+fib(n-2)}
func main(){
 n:=int64(len(os.Args[1]))
 if n<10 {fmt.Println(fib(n+23));return}
 x,hits:=int64(1),int64(0)
 for i:=int64(0);i<n*10000;i++{x=x*48271%2147483647;if x%7==0{hits++}}
 fmt.Println(x+hits)
}
```

### math.py

```python
import sys
def fib(n):return n if n<2 else fib(n-1)+fib(n-2)
def run(n):
 if n<10:return fib(n+23)
 x,hits=1,0
 for _ in range(n*10000):
  x=x*48271%2147483647
  if x%7==0:hits+=1
 return x+hits
print(run(len(sys.argv[1])))
```

### math.js

```javascript
function fib(n){return n<2?n:fib(n-1)+fib(n-2)}
function run(n){
 if(n<10)return fib(n+23);
 let x=1,hits=0;
 for(let i=0;i<n*10000;i++){x=x*48271%2147483647;if(x%7===0)hits++}
 return x+hits;
}
console.log(run(process.argv[2].length))
```

## Input and aggregation

Use Python 3.12.3 for the seeded generator. Keep the two files separate.
Use the [repository scanner](../../../../benchmarks/jq_1gb/prpl_jq.prpl) at Level 3.

```bash
python3 data.py
prpl build --level 3 jq_1gb/prpl_jq.prpl -o scan
go build -o scanGo scan.go
./scan varied
./scanGo varied
python3 scan.py varied
jq -nr -f reduce.jq varied
```

Repeat with escaped. For search use the patterns in the [comparison](comparisons.md#search).
Use the flag sequence shown below. Omit -F for the regular expression and pass -E to GNU grep instead.

```bash
prpl-grep -F -c checkout varied
/usr/bin/rg -F -c checkout varied
/usr/bin/rg --no-mmap -F -c checkout varied
grep -F -c checkout varied
```

### data.py

```python
import random,json
rng=random.Random(137)
hits=total=0
with open('varied','w') as f,open('escaped','w') as g:
 for i in range(100000):
  service=rng.choice(['search','checkout','billing'])
  level=rng.choice(['info','error','warn'])
  ms=rng.randrange(1001)
  fields=[('level',level),('service',service),('latency_ms',ms),('seq',i),('meta',{'tags':['app','api'],'token':'x'*rng.randrange(16,257)})]
  rng.shuffle(fields)
  if service=='checkout' and level=='error' and ms>250:
   hits+=1
   total+=ms
  row=json.dumps(dict(fields),separators=(',',':'))
  print(row,file=f)
  print(row.replace('checkout',r'check\u006fut'),file=g)
print(hits,total)
```

### scan.py

```python
import json,sys
m=s=n=0
with open(sys.argv[1]) as f:
 for row in f:
  n+=1
  r=json.loads(row)
  if r['level']=='error' and r['service']=='checkout' and r['latency_ms']>250:
   m+=1
   s+=r['latency_ms']
print(n,m,s)
```

### scan.go

```go
package main
import("fmt";"os";"bufio";"encoding/json")
type Event struct {
 Service string
 Level string
 Latency int64 `json:"latency_ms"`
}
func main(){
 f,e:=os.Open(os.Args[1]);if e!=nil{panic(e)};defer f.Close()
 rows:=bufio.NewScanner(f)
 var n,m,s int64
 for rows.Scan(){
  n++
  var r Event
  if e:=json.Unmarshal(rows.Bytes(),&r);e!=nil{panic(e)}
  if r.Service=="checkout" && r.Level=="error" && r.Latency>250{m++;s+=r.Latency}
 }
 if e:=rows.Err();e!=nil{panic(e)}
 fmt.Println(n,m,s)
}
```

### reduce.jq

```jq
reduce inputs as $e ([0,0,0]; .[0] += 1 | if ($e.level == "error" and $e.service == "checkout" and $e.latency_ms > 250) then [.[0],.[1]+1,.[2]+$e.latency_ms] else . end) | @tsv
```

## Execution and memory

Build both fixtures at Level 2. Keep the command line empty for the worker experiment.
Replace cap 1 with each tested setting before building. The memory experiment scales by argument length.

### cap.prpl

```prpl
fn work(seed: int): int {
    let mut x = seed
    for j in 0..50000 {
        x = (x * 48271) % 2147483647
    }
    return x
}

fn main(args: text[]) {
    let values = for i in 1..=64 cap 1 {
        yield work(i)
    }
    let mut result = 0
    for value in values {
        result += value
    }
    print(result)
}
```

### memory.prpl

```prpl
use "std/mem"
fn count(args: text[]): int {
    let n = len(args[0]) * 10000
    let size = mem.limit(1<MB>) {
        let values = for i in 0..n cap 4 {
            yield i
        }
        return len(values)
    } or -1
    return size
}

fn main(args: text[]) {
    print(count(args))
}
```

## Machine and measurement

These commands ran on the [same host](benchmarks.md#reproduction) under LC_ALL=C.
The CPU governor reported powersave. Different experiments sometimes overlapped on separate CPU sets.
GNU time supplied child RSS. The parent recorded elapsed time around GNU time with perf_counter_ns.
The parent used wait4 for user and system CPU time. Both include wrapper overhead.
Each command starts a new process. Timings include loading, printing, exit and writing the small time report.
Capture stdout and stderr. Check status and compare results after stopping the clock.
For the scanner parse named fields because watermarks and timestamps change.

Shuffle peer order each round using Python random.Random(137), seeded once per series.
The order column preserves actual order within a round. Use only positive rounds for statistical summaries.
Use inclusive quartiles. No measured sample was removed from the reported series.
Exploratory runs are separate. One hit F006 and another overlapped a competing run on the same core.
The final compute series moved to CPU 10. Several toolchains keep compiler caches.
The [pyperf measurement guidance](https://pyperf.readthedocs.io/en/latest/system.html) explains why isolation matters.
This shared machine lacks exclusive CPU reservation and fixed clocks. Avoid treating small differences as stable rankings.

## SHA-256 of more executables and data

```text
38a0a424939ca273f6307f917b71e3bc9d1286efc758601aa4dc1616e9171f7d  math
cb7aaf06c84db7c646bb9bee48cfb4d6252f857f3cea47983b4c1a256101a295  C
2645f460767ad4d6a7699cf663ea4249da9c6907d0b79a845160d02ec8261c05  Rust
76643908c897d0785a614bcc1da88b9fae9f8685172532312b5a7bfc6b5d25c2  Zig
642c9d5e8322dd9f37bdf986d3661e0841d8f927f10fe170cb537b1e269a6298  Go
5eb7278dc24cd594050384869fba5400a7fede1081a754ce942f07349770f3d1  scan
764b7709a1b7a0b66ba62fe65dcc70b067341f2901dd011411b39408a7655baa  scanGo
264b4f4621d5af2c8e35bf2855244f65a32184fe37bcc814302e031f7b627b3f  varied
6ed188044be7c2f6ba1a66ed776b20bd76f80adbe099156e25afb30f88d6639e  escaped
fcf855ef7488c93686ad3308bff48a9f905c72e5d769969f34661865d711c39d  cap1
359d029ab6af00945ee90bac17cd545681a4576ca6fca822cb4c0b8183aaba50  cap2
058fb585d4591f2ca3bd5e086d4991970f7433f09a571462ae18ff660f8dd0df  cap4
f87f9eb8f5d51f018b6431db8f406709fc408e98c15495d9a18c3079f395043c  cap8
0a8c9b5c1562acc860f93025b2f19d4ffe15e0ad558e9374f387c4d8ffca9ccc  memory
```
