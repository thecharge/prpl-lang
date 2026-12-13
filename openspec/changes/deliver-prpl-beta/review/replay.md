# Inputs for the second benchmark pass

[Runtime results](runtime-bench.md) · [Workflow results](workflow-bench.md) · [First pass](fixtures.md)

These are review fixtures in Markdown. They run only in a new disposable directory.
Use Linux x86-64, Python 3, GCC 13.3, Go 1.26.1, GNU time and the [pinned packaged CLI](benchmarks.md#sha-256-identities).
The host had an AMD Ryzen 7 PRO 8840HS. CPU 10 was available. Record a substitute if necessary.
Keep the checkout read-only for these runs. Use an isolated cache and copies of the packages.
In the following setup, start at the repository root with the packaged `prpl` on PATH.

```bash
export ROOT="$PWD"
export D="$(mktemp -d)"
cd "$D"
export PRPL_CACHE_DIR="$D/cache" ZIG_GLOBAL_CACHE_DIR="$D/zig" GOCACHE="$D/go-cache" LC_ALL=C
mkdir bin
cp "$(command -v prpl)" bin/prpl
export PATH="$D/bin:$PATH"
cp -R "$ROOT/examples/06_memory_backends" "$ROOT/examples/21_payments_workspace" "$ROOT/examples/http_api_service" .
```

## Configuration

Run this Python fixture first. It prepares the tree package for tool timings.

```python
from pathlib import Path
import shutil, subprocess as sp,hashlib,time,csv
with open('memory.csv','w') as f:
 w=csv.writer(f,lineterminator='\n');w.writerow(['case','operation','exit','ms','sha256','outcome'])
 for k in ['tree','slab','auto','fixed_slab','unsupported','disk','typo','tiny','missing']:
  d=Path(k)
  if not d.exists():shutil.copytree('06_memory_backends',d)
  cfg=Path('06_memory_backends/cluster.toml').read_text()
  pkg=Path('06_memory_backends/pkg.toml').read_text()
  if k in ['tree','slab','auto','fixed_slab']:
   pkg=pkg.replace('["tree", "slab"]','["tree", "slab", "auto", "fixed_slab"]').replace('preferred = "tree"',f'preferred = "{k}"')
   cfg=cfg.replace('"slab"',f'"{k}"')
  else:
   cfg=cfg.replace('"slab"','"fixed_slab"') if k=='unsupported' else cfg.replace('"none"','"disk"') if k=='disk' else cfg.replace('"slab"','"tre"') if k=='typo' else cfg.replace('64MB','1KB') if k=='tiny' else cfg.replace('budget = "64MB"','')
  (d/'cluster.toml').write_text(cfg);(d/'pkg.toml').write_text(pkg)
  for op in ['check','run --vm','build','run','profile --by-package','profile --slots']:
   start=time.perf_counter()
   p=sp.run(['prpl']+op.split()+['main.prpl']+(['-o','app'] if op=='build' else []),cwd=d,capture_output=True,timeout=60)
   ms=round((time.perf_counter()-start)*1000,3)
   sha=hashlib.sha256((d/'app').read_bytes()).hexdigest() if op=='build' and not p.returncode else ''
   line=[k,op,p.returncode,ms,sha,(p.stdout+p.stderr).decode().strip().replace('\n',' / ')[:450]]
   w.writerow(line);f.flush()
```

## Allocator

Save the following two C fixtures as `alloc.c` and `pressure.c`.
They exercise [runtime/c11](../../../../runtime/c11/), independently of the installed compiler.
Keep assertions enabled. GCC warned about an ignored `ftruncate` result in `prpl_slab.c` at line 406.

```c
#include "prpl_rt.h"
#include <assert.h>
#include <stdio.h>
#include <time.h>
#include <string.h>
static long ns(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return 1000000000L*t.tv_sec+t.tv_nsec;}
static void bench(int mode,int bytes,int round){
    prpl_owner_table_reset();
    int owner=prpl_owner_register(mode?PRPL_BACKEND_SLAB:PRPL_BACKEND_TREE,PRPL_SPILL_ALLOW,PRPL_ISOLATION_SHARED);
    prpl_tree_region_t t;prpl_tree_init(&t,owner);
    prpl_slab_t s;assert(prpl_slab_init(&s,32768,NULL));
    unsigned char src[256],dst[256];memset(src,7,256);
    int total=0;long begin=ns();
    for(int k=0;k<2000;k++){
      for(int i=0;i<64;i++){
        src[0]=i;
        if(!mode){
          void *p=prpl_tree_alloc(&t,bytes);assert(p);memcpy(p,src,bytes);memcpy(dst,p,bytes);
        }else{
          int slot=prpl_slab_alloc(&s,owner,1,src,bytes,false);assert(slot>=0);
          assert(prpl_slab_read(&s,slot,dst,bytes));
        }
        total+=dst[0]+dst[bytes-1];
      }
      if(!mode)prpl_tree_reset(&t);else prpl_slab_free_region(&s,1);
    }
    long end=ns();assert(total==4928000);
    printf("%s,%d,%d,128000,%ld,%d\n",mode?"slab":"tree",bytes,round,end-begin,total);
    prpl_tree_free(&t);prpl_slab_destroy(&s);
}
int main(){
  puts("backend,payload_bytes,round,operations,elapsed_ns,checksum");
  for(int j=0;j<=21;j++)for(int b=16;b<=256;b*=4){bench(j%2,b,j);bench(1-j%2,b,j);}
  return 0;
}
```

```c
#include "prpl_rt.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
int main(){
 prpl_owner_table_reset();
 int a=prpl_owner_register(PRPL_BACKEND_SLAB,PRPL_SPILL_ALLOW,PRPL_ISOLATION_SHARED);
 int b=prpl_owner_register(PRPL_BACKEND_SLAB,PRPL_SPILL_FORBID,PRPL_ISOLATION_ARENA);
 unsigned char buf[256],out[256];memset(buf,42,256);
 for(int k=0;k<5;k++){
  prpl_slab_t s;assert(prpl_slab_init(&s,256,k==4?NULL:"spillfile"));
  int x=prpl_slab_alloc(&s,k==1?b:a,1,buf,256,k==2);assert(x==0);
  if(k!=3) prpl_slab_pause_region(&s,1);
  int y=prpl_slab_alloc(&s,a,2,buf,256,false);
  size_t prev=s.live_ram_bytes;
  assert(prpl_slab_read(&s,x,out,256));assert(memcmp(out,buf,256)==0);
  printf("case %d second %d before %zu after %zu spill %lu reload %lu\n",k,y,prev,s.live_ram_bytes,s.spill_events,s.reload_events);
  prpl_slab_free_region(&s,1);prpl_slab_free_region(&s,2);assert(!s.live_ram_bytes);
  if(k==1){memset(out,0,256);assert(!memcmp(s.data[x],out,256));puts("wipe ok");}
  prpl_slab_destroy(&s);
 }
 for(int j=255;j<=257;j++)printf("auto %d short %d long %d\n",j,prpl_select_backend(j,false),prpl_select_backend(j,true));
 prpl_tree_region_t t;prpl_tree_init(&t,prpl_owner_register(PRPL_BACKEND_TREE,PRPL_SPILL_ALLOW,PRPL_ISOLATION_SHARED));
 for(int j=0;j<20;j++){
  for(int i=0;i<1024;i++){void *p=prpl_tree_alloc(&t,256);assert(p);memset(p,1,256);}
  if(j==0||j==9||j==19)printf("tree round %d pages %zu total %zu\n",j+1,t.page_count,t.total_bytes);
  prpl_tree_reset(&t);
 }
 prpl_tree_free(&t);
}
```

```bash
R="$ROOT/runtime/c11"
for fixture in alloc pressure; do
  gcc -std=gnu11 -O2 -Wall -Wextra -I "$R" "$fixture.c" "$R"/prpl_{tree,slab,owner,mem}.c -lm -pthread -o "$fixture"
done
taskset -c 10 ./alloc > alloc.csv
./pressure
```

## Bounded ring

Save this program as `ring.prpl`. Run `prpl run --vm --level 2 ring.prpl` for the separate VM control.

```prpl
use "std/queue"
let mut r: Ring<int> = queue.ring(100)
for i in 0..1000000 {
    queue.push(r, i)
}
let values = queue.items(r)
print(len(values))
print(values[0])
print(values[99])
```

The timing fixture uses GNU time to avoid including the Python parent's peak RSS.

```python
import os,socket,subprocess as sp,time,csv,json,http.client,statistics as st
from pathlib import Path as P
os.sched_setaffinity(0,{10})
now=time.perf_counter_ns
with open('rings.csv','w') as f:
 w=csv.writer(f,lineterminator='\n');w.writerow('pushes round wall_ms rss_KiB length first last'.split())
 for n in (1000,100000,1000000,5000000):
  P('stress.prpl').write_text(P('ring.prpl').read_text().replace('1000000',str(n)))
  sp.run('prpl build --level 2 stress.prpl -o stress'.split(),check=True)
  for j in range(12):
   t=now();p=sp.run(['/usr/bin/time','-f','%M','./stress'],capture_output=True,check=True);elapsed=now()-t
   a=list(map(int,p.stdout.split()));assert a==[100,n-100,n-1]
   w.writerow([n,j,elapsed/1e6,int(p.stderr),*a])
```

## HTTP comparison

Save the reference server as `peer.go`.
Build with `go build -o http_api_service/peer peer.go`.
In `http_api_service`, run `prpl build main.prpl -o service`. Return to the scratch root before starting the client.

```go
package main
import("net/http";"os";"io";"encoding/json";"net";"strconv";"context")
func main(){
 l,err:=net.Listen("tcp",os.Args[1]);if err!=nil{panic(err)}
 count,_:=strconv.Atoi(os.Args[2]);done:=make(chan bool,1)
 h:=func(w http.ResponseWriter,r *http.Request){
  w.Header().Set("Content-Type","application/json")
  var v map[string]any
  switch r.URL.Path {
   case "/health": v=map[string]any{"ok":true,"service":"prpl-http-api","version":"1.0.0-alpha.1"}
   case "/echo": b,_:=io.ReadAll(r.Body);v=map[string]any{"method":r.Method,"path":r.URL.Path,"query":r.URL.RawQuery,"body":string(b)}
   default:w.WriteHeader(404);v=map[string]any{"error":"not_found","path":r.URL.Path}
  }
  json.NewEncoder(w).Encode(v)
  count--;if count==0{done<-true}
 }
 s:=http.Server{Handler:http.HandlerFunc(h)};go s.Serve(l);<-done;s.Shutdown(context.Background())
}
```

The Python driver checks semantic JSON equivalence. Check for 5,418 data rows, all match flags set and 18 normal exits.
Reject any exception, timeout or incomplete set. The driver prints diagnostics and continues to preserve partial observations.

```python
import os,socket,subprocess as sp,time,csv,json,http.client,statistics as st
from pathlib import Path as P
os.sched_setaffinity(0,{10})
now=time.perf_counter_ns
with open('traffic.csv','w') as f:
 w=csv.writer(f,lineterminator='\n');w.writerow('engine batch index route latency_us status matches'.split())
 for j in range(6):
  for mode in list(__import__('itertools').permutations(['vm','native','go']))[j]:
   with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
   cmd=(['prpl','run','--vm','main.prpl','--'] if mode=='vm' else ['./service' if mode=='native' else './peer'])+['127.0.0.1:'+str(port),'301']
   t=now();p=sp.Popen(cmd,cwd='http_api_service',stdout=sp.PIPE,stderr=sp.PIPE)
   try:
    for i in range(301):
     method,route,b,status,exp=[('GET','/health','',200,dict(ok=True,service='prpl-http-api',version='1.0.0-alpha.1')),('POST','/echo?v=1','hello',200,dict(method='POST',path='/echo',query='v=1',body='hello')),('GET','/missing','',404,dict(error='not_found',path='/missing'))][i%3]
     while True:
      a=now();c=http.client.HTTPConnection('127.0.0.1',port,timeout=2)
      try:c.request(method,route,b);break
      except ConnectionRefusedError:
       if p.poll()!=None or now()-t>2000000000:raise
       time.sleep(.002)
     r=c.getresponse();data=r.read();c.close();elapsed=now()-a
     ok=r.status==status and 'application/json' in r.getheader('Content-Type','') and json.loads(data)==exp
     if not ok and i<4:print(r.status,r.headers,data)
     w.writerow([mode,j,i,route,elapsed/1000,r.status,int(ok)])
    print(mode,j,p.wait(3),(now()-t)/1e6)
   except Exception as e:print(e)
   finally:
    if p.poll()==None:p.kill()
    print(str(p.communicate())[:245])
   f.flush()
```

## Package rehearsal

The following Python fixture requires local `dist` files matching [the recorded hashes](subjects.csv).
Keep the destination registries inside the empty scratch directory. The test deliberately reuses a temporary version number.
Stop if either destination exists before the run. The final state supplies both lockfiles for the tool measurements.

```python
import os,hashlib,time,csv,subprocess as sp,shutil,json
from pathlib import Path as P
root=P(os.environ['ROOT'])
d=P.cwd()
os.environ.pop("PRPL_SIGNING_KEY",None)
f=open('journeys.csv','w')
w=csv.writer(f,lineterminator='\n')
w.writerow(['step','directory','command','exit','ms','stdout_sha256','result'])
def run(k,cmd,path='.',data=None):
 start=time.perf_counter_ns()
 p=sp.run(cmd.split(),cwd=path,input=data,capture_output=True,timeout=60)
 t=round((time.perf_counter_ns()-start)/1e6,3)
 s=(p.stdout+p.stderr).decode(errors='replace').strip().replace(str(d),'<scratch>').replace(str(root),'<repo>').replace('\n',' / ')
 w.writerow([k,path,cmd.replace(str(d),'<scratch>').replace(str(root),'<repo>'),p.returncode,t,hashlib.sha256(p.stdout).hexdigest(),s[:455]])
 f.flush();print(k,p.returncode,s[:110],flush=True)
 return p.stdout
def digest(p):return hashlib.sha256(P(p).read_bytes()).hexdigest()
def note(k,line):
 w.writerow([k,'','observation','','','',line]);f.flush();print(k,line,flush=True)
a=next((root/'dist').glob('prpl-v*-linux*.gz'))
prefix=d/'clean'
install='bash '+str(root/'dist/install.sh')+' --prefix '+str(prefix)+' --archive '
run('install',install+str(a))
note('installed-files',' '.join(str(x.relative_to(prefix)) for x in prefix.rglob('*') if x.is_file()))
prev=digest(prefix/'bin/prpl')
os.environ['PATH']=str(prefix/'bin')+':'+os.environ['PATH']
bad=d/'altered';bad.mkdir()
shutil.copy(a,bad); shutil.copy(root/'dist/SHA256SUMS.txt',bad)
with (bad/a.name).open('ab') as b:b.write(b'x')
run('bad-upgrade',install+str(bad/a.name))
note('unchanged',str(prev==digest(prefix/'bin/prpl'))+' '+prev)
run('tool-identity','prpl about')
run('init','prpl init journey')
for q in ['check main.prpl','run --vm main.prpl','test main_test.prpl','build main.prpl -o hello']:
 run('starter-'+q.split()[0],'prpl '+q,'journey')
run('hello','./hello','journey')
run('license','prpl audit --licenses','journey')
run('version','prpl version --json','journey')
run('publish-metadata','prpl publish --registry ../registry --branch main .','journey')
j=P('journey')
(j/'pkg.toml').write_text((j/'pkg.toml').read_text()+'\n[[package.authors]]\nname = "Review"\n')
run('publish-duplicate','prpl publish --registry ../registry --branch main .','journey')
p=j/'main_test.prpl'
p.write_text(p.read_text().replace('greet','test_greet'))
run('require-key','prpl publish --require-signature --registry ../unsigned --branch main .','journey')
note('failed-output',' '.join(str(x) for x in P('unsigned').rglob('*') if x.is_file()))
run('local-release','prpl publish --registry ../registry --branch main .','journey')
art=P('registry/journey/0.1.0/artifact.tar.gz')
if art.exists():
 run('contents','tar tzf '+str(art));P('unpack').mkdir();run('unpack','tar xzf '+str(art)+' -C unpack')
 run('consumer','prpl run --vm main.prpl','unpack')
 run('consumer-test','prpl test --vm main_test.prpl','unpack')
 before=digest(art)
 main=j/'main.prpl';main.write_text(main.read_text().replace('Hello,','Welcome,'))
 run('same-version','prpl publish --registry ../registry --branch main .','journey')
 note('archive-unchanged',str(digest(art)==before))
ws=P('21_payments_workspace')
lock=ws/'prpl.lock'
initial=digest(lock)
for k,q in [('regenerate','lock --offline'),('verify','lock --frozen --offline'),('audit','audit --strict'),('bill','audit --sbom'),('vm','run --vm app/main.prpl'),('native','run app/main.prpl'),('root-build','build --frozen --offline app/main.prpl -o appbin')]:
 out=run(k,'prpl '+q,ws)
 if k=='bill':
  try:note('sbom-components',str([(i['name'],i['version']) for i in json.loads(out)['components']]))
  except Exception:note('sbom-components','unreadable')
note('stable',str(initial==digest(lock))+' '+digest(lock))
run('member-build','prpl build --frozen --offline main.prpl -o ../appbin',ws/'app')
lib=ws/'money/lib.prpl';text=lib.read_text()
lib.write_text(text.replace('100 + cents','100 + cents + 1'))
run('edited-dep','prpl lock --frozen --offline',ws)
note('preserved-lock',str(initial==digest(lock)))
lib.write_text(text);run('restore','prpl lock --frozen --offline',ws)
m=ws/'money/pkg.toml';text=m.read_text();m.write_text(text.replace('MIT','GPL-3.0-only'))
run('denied-license','prpl audit --strict',ws)
m.write_text(text);run('allowed-license','prpl audit --strict',ws)
run('member-lock','prpl lock --offline',ws/'app')
run('member-rebuild','prpl build --frozen --offline main.prpl -o ../appbin',ws/'app')
if (ws/'appbin').exists():run('member-exec','./appbin',ws)
run('workspace-recheck','prpl lock --frozen --offline',ws)
for k,q in [('coverage','test --coverage'),('mutation','mutate'),('fuzz','test --fuzz'),('vm','test --vm'),('native','test'),('tier','test --tier e2e')]:
 run('http-'+k,'prpl '+q+' main.prpl','http_api_service')
```

## Package graph

Run from the scratch root. Use fresh graph directories for each series.
The packages declare dependencies through manifests. No application import or build is needed for these four commands.

```python
import os,csv,time,hashlib,subprocess as sp,json,statistics
from pathlib import Path as P
os.sched_setaffinity(0,{10})
w=csv.writer(open('graphs.csv','w'),lineterminator='\n');w.writerow('fanout step round ms exit lock_sha256 roots dependencies components outcome'.split())
for n in (2,30,126,510):
 d=P('graph'+str(n));d.mkdir(exist_ok=True)
 middle=[f'part{i:03}' for i in range(n)]
 names=['application',*middle,'shared']
 (d/'pkg.toml').write_text('[workspace]\nmembers = '+json.dumps(names)+'\n')
 for name in names:
  p=d/name;p.mkdir(exist_ok=True)
  deps=middle if name=='application' else [] if name=='shared' else ['shared']
  (p/'pkg.toml').write_text(f'[package]\nname = "{name}"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\nowner = "Review"\ndescription = "Package sample."\n\n[dependencies]\n'+''.join(k+' = { path = "../'+k+'" }\n' for k in deps))
  (p/'lib.prpl').write_text('export fn value_'+name+'(): int {\n    return 7\n}\n')
 f=d/'prpl.lock'
 def run(k,op,j):
  t=time.perf_counter_ns();p=sp.run(['prpl']+op.split(),capture_output=True,cwd=d,timeout=45);ms=(time.perf_counter_ns()-t)/1e6
  b=f.read_bytes() if f.exists() else b'';sha=hashlib.sha256(b).hexdigest()
  components='';out=(p.stdout+p.stderr).decode().strip().split('\n')[0]
  if k=='sbom' and p.returncode==0:
   components=len(json.loads(p.stdout)['components'])
   assert sorted(i['name'].split('@')[0] for i in json.loads(p.stdout)['components'])==sorted(names)
   out='all names matched'
  w.writerow([n,k,j,round(ms,4),p.returncode,sha,b.count(b'[[root]]'),b.count(b'[[package]]'),components,out[:175]])
  if j==0:print(n,k,p.returncode,round(ms),out[:82])
  return sha,p.returncode
 first,rc=run('initial','lock --offline',0)
 if rc:continue
 for j in range(6):
  for k,op in [('verify','lock --frozen --offline'),('resolve','lock --offline'),('audit','audit --strict'),('sbom','audit --sbom')]:
   sha,rc=run(k,op,j);assert sha==first and rc==0
 p=d/'shared/lib.prpl';src=p.read_text();p.write_text(src.replace('return 7','return 8'))
 run('edited-leaf','lock --frozen --offline',0);p.write_text(src)
 run('recovery','lock --frozen --offline',0)
```

## Tests and documentation

Create `checks/tiers.prpl` with this content. Write `ok` and a newline to `checks/f.txt`.
Run `prpl test --vm --update tiers.prpl` inside `checks` once to create the reference snapshot.

```prpl
use "std/testing"
@unit
test "math" {
    assert(1 + 1 == 2, "sum")
}
@integration
test "file" {
    let d = read("f.txt")
    assert(is_ok(d), "file exists")
}
@e2e
test "snapshot" {
    testing.snapshot("hello", "greeting")
}
```

In a second empty directory create `lesson.prpl`.

```prpl
/// Check the total.
@doc("language/01-total")
test "total" {
    assert(1 + 1 == 2, "sum")
    print(2)
}
```

Run `prpl doc lesson.prpl` and `prpl doc --check lesson.prpl`.
Change 2 to 3 in the assertion, regenerate and expect E037. Restore 2.
Append `drift` to `docs/kb.json`, expect check to fail, regenerate and recheck.

## Tools

Run this timing fixture at the scratch root after the package, configuration and snapshot setup.
The numbered spell corpora contain one known word or typo per file.
Each tool row records the stdout hash. Round zero includes an abbreviated sample of the output.

```python
import os,csv,json,hashlib,time,statistics as st,subprocess as sp,random
from pathlib import Path as P
os.sched_setaffinity(0,{10})
cases={}
for n in [100,1000]:
 for ty in ['teh','the']:
  path=P(ty+str(n));path.mkdir(exist_ok=True)
  for i in range(n):(path/f'{i:04}.prpl').write_text(f'// {ty} user input\nprint(7)\n')
  cases[str(path)]=(str(path),'spell --json .')
for name,cmd in [('profile','profile --slots main.prpl'),('sig','sig .'),('ast','ast --json main.prpl'),('shake','shake main.prpl'),('sec','sec main.prpl'),('fmt','fmt --check main.prpl'),('version','version --json'),('config','config --json'),('diag','diag')]:
 cases[name]=('tree',cmd)
for name,cmd in [('lock','lock --frozen --offline'),('audit','audit --strict'),('bill','audit --sbom')]:cases[name]=('21_payments_workspace',cmd)
for name,cmd in [('unit','test --vm'),('coverage','test --coverage'),('mutation','mutate'),('fuzz','test --fuzz')]:cases[name]=('http_api_service',cmd+' main.prpl')
cases['tiers']=('checks','test --vm tiers.prpl')
cases['clean-install']=('.','')
root=P(os.environ['ROOT'])
archive=next((root/'dist').glob('prpl-v*-linux-x86_64.tar.gz'))
with open('tools.csv','w') as f:
 w=csv.writer(f,lineterminator='\n');w.writerow('case round order exit ms sha256_stdout observation'.split())
 rng=random.Random(384)
 for j in range(33):
  items=list(cases);rng.shuffle(items)
  for idx,k in enumerate(items):
   cwd,cmd=cases[k];args=['prpl']+cmd.split() if cmd else ['bash',str(root/'dist/install.sh'),'--prefix',str(P.cwd()/f'prefix-{j}'),'--archive',str(archive)]
   t=time.perf_counter_ns();p=sp.run(args,cwd=cwd,capture_output=True,timeout=10);ms=(time.perf_counter_ns()-t)/1e6
   o=(p.stdout+p.stderr).decode().strip().replace(str(P.cwd()),'.').replace('\n',' / ')
   if k.startswith(('teh','the')):
    v=json.loads(p.stdout);n=int(k[3:]);assert v['files_checked']==n and len(v['issues'])==(n if k.startswith('teh') else 0)
    assert all(i['word']=='teh' and i['start']==3 and i['end']==6 for i in v['issues'])
    o=f"{n} files {len(v['issues'])} issues"
   if k=='clean-install':o=hashlib.sha256(P(f'prefix-{j}/bin/prpl').read_bytes()).hexdigest();assert o==hashlib.sha256(P('bin/prpl').read_bytes()).hexdigest()
   if k=='bill':assert len(json.loads(p.stdout)['components'])==4
   if k=='tiers':assert 'unit 1, integration 1, e2e 1' in o
   w.writerow([k,j,idx,p.returncode,round(ms,6),hashlib.sha256(p.stdout).hexdigest(),o[:120] if not j or k.startswith(('the','teh')) else ''])
   if not j:print(k,p.returncode,o[:92])
  f.flush()
```

## Editing and debugging

Create `quality/main.prpl` and `quality/guide.md` with the two following contents.
The Markdown fixture uses a fenced code example. Replace each `~~~` marker with three backticks before saving.

```prpl
/// Calcluate teh performace score.
// Recieve user inpt.
fn calcluate_total(userInpt: int): int {
    return userInpt
}
print(calcluate_total(7))
print("teh")
```

```markdown
This documetation has teh typo.
Use `calcluate_fn` in code.

~~~prpl
// teh
~~~
```

Create the four files under `extras` from the final [quality rows](quality.csv).
Each `↵` stands for a newline. Keep the configured dictionary beside the manifest.
Use the following Python fixture for the edit, tier, snapshot, LSP and DAP sequences.

```python
from pathlib import Path as P
import subprocess as sp,json,hashlib,time,csv,shutil
f=open('quality.csv','w');w=csv.writer(f,lineterminator='\n');w.writerow('case directory command exit ms result'.split())
def run(k,cmd,cwd='checks',inp=b''):
 t=time.perf_counter_ns();p=sp.run(['prpl']+cmd.split(),cwd=cwd,input=inp,capture_output=True,timeout=10)
 obs=(p.stdout+p.stderr).decode()
 if cmd.startswith('spell --json'):
  issues=json.loads(p.stdout)['issues']
  assert all((P(cwd)/v['file']).read_bytes()[v['start']:v['end']].decode()==v['word'] for v in issues)
  obs=' '.join("%s@%s:%s"%(v['word'],v['line'],v['column']) for v in issues)
 if inp:
  frames=p.stdout.split(b'Content-Length: ')[1:];ms=[json.loads(i.split(b'\r\n\r\n',1)[1]) for i in frames]
  P(k+'.json').write_text(json.dumps(ms,indent=2))
  if cmd=='lsp':
   obs=str([[i['message'].split(':')[0] for i in m['params']['diagnostics']] for m in ms if m.get('method')=='textDocument/publishDiagnostics'])+str([i['title'] for m in ms if m.get('id')==2 for i in m.get('result',[])])
  else:obs=str([(i.get('command',i.get('event')),i.get('success'),i.get('body',{}).get('result',i.get('body',{}).get('output',''))) for i in ms])
 w.writerow([k,cwd,cmd,p.returncode,round((time.perf_counter_ns()-t)/1e6,3),obs.strip().replace('\n',' / ').replace(str(P.cwd()),'.')[:950]])
def note(k,v):w.writerow([k,'','observation','','',v])
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
for k in ['quality','extras']:
 run(k,'spell --json .',k)
run('ignore','spell --check .','quality')
run('fix','spell --fix .','quality')
def hashes():return ' '.join(sha(P('quality')/k) for k in ('main.prpl','guide.md'))
note('hashes',hashes());run('refix','spell --fix .','quality');note('after',hashes());run('clean','spell --check .','quality');run('check','run --vm main.prpl','quality')
run('missing','spell --check missing','quality')
p=P('checks/collision.prpl');p.write_text('let input = 1\nlet inpt = 2\nprint(input + inpt)\n')
for k,c in [('before','run --vm'),('rename','spell --fix'),('after-fix','check'),('after-vm','run --vm')]:run(k,c+' collision.prpl')
note('edited',p.read_text().replace('\n',' / '))
p=P('checks/tiers.prpl');snap=P('checks/__snapshots__/tiers.prpl.snap');s=p.read_text()
for tier in ['unit','integration','e2e','bad']:run(tier,'test --vm --tier '+tier+' tiers.prpl')
note('original',sha(snap));p.write_text(s.replace('hello','hello2'));run('drift','test --vm tiers.prpl');note('after-drift',sha(snap));p.write_text(s);run('restored','test --vm tiers.prpl')
p=P('checks/f.txt');p.rename('checks/f.bak');run('absent','test --vm --tier integration tiers.prpl');P('checks/f.bak').rename(p);run('recover','test --vm --tier integration tiers.prpl')
p=P('checks/one.prpl');p.write_text('let x=2\nprint(x)\n')
for k,c in [('drift-fmt','fmt --check'),('format','fmt'),('verify','fmt --check'),('repeat','fmt'),('run','run --vm')]:run(k,c+' one.prpl');note(k+'-sha',sha(p))
p=P('extras/main.prpl');uri=p.resolve().as_uri();doc=dict(uri=uri)
def frames(msg):
 out=b''
 for m in msg:
  data=json.dumps(m).encode();out+=f'Content-Length: {len(data)}\r\n\r\n'.encode()+data
 return out
msg=[dict(jsonrpc='2.0',method=method,params=params,**({'id':id} if id else {})) for method,id,params in [('initialize',1,dict(rootUri=p.parent.resolve().as_uri(),capabilities={})),('initialized',0,{}),('textDocument/didOpen',0,dict(textDocument=dict(uri=uri,text=p.read_text(),version=1,languageId='prpl'))),('textDocument/codeAction',2,dict(textDocument=doc,context=dict(diagnostics=[]),range=dict(start=dict(line=0,character=0),end=dict(line=0,character=41)))),('textDocument/didChange',0,dict(textDocument=dict(uri=uri,version=2),contentChanges=[dict(text='print(7)\n')])),('shutdown',3,None),('exit',0,None)]]
run('editor','lsp','extras',frames(msg))
p=P('checks/debug.prpl');p.write_text('let alpha = 10\nlet beta = 32\nlet total = alpha + beta\nlet cfg = { mode: "debug", retries: 3 }\nprint("sum={total}")\n')
prog=str(p.resolve());msg=[dict(seq=i+1,type='request',command=k,arguments=args) for i,(k,args) in enumerate([('initialize',dict(adapterID='prpl')),('launch',dict(program=prog)),('setBreakpoints',dict(source=dict(path=prog),breakpoints=[{'line':2},{'line':5}])),('configurationDone',{}),('threads',{}),('stackTrace',dict(threadId=1)),('scopes',dict(frameId=1)),('variables',dict(variablesReference=1)),('evaluate',dict(expression='total')),('evaluate',dict(expression='cfg.mode')),('next',dict(threadId=1)),('continue',dict(threadId=1)),('continue',dict(threadId=1)),('disconnect',{})])]
run('debug','dap','checks',frames(msg))
```

For the E003 control, write `let a = 1`, `a = 2` and `print(a)` on separate lines.
Run `check --json`, `fix`, `check`, `fix` and `run --vm` in order.
Inspect `debug.json` at the first stopped event and compare the reported frame line with all variable declarations.
The [recorded results](quality.csv) append these observations and final fixture contents after the scripted rows.
Timings in quality rows include some response processing. Use [tools.csv](tools.csv) for command comparisons.
