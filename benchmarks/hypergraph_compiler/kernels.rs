fn valid(n:i64,s:i64,q:i64)->bool{(1..=262144).contains(&n)&&(0..=1000000).contains(&s)&&(1..=4096).contains(&q)}
#[no_mangle]
pub extern "C" fn stream_eager(n:i64,seed:i64,q:i64)->i64 {
 if !valid(n,seed,q){return -1}
 let input:Vec<i64>=(0..n).map(|i|i+seed).collect();
 let mut selected=Vec::with_capacity(n as usize);
 for &x in &input {if x%4!=0 {selected.push(x)}}
 let mapped:Vec<i64>=selected.iter().map(|x|x%1024+1).collect();
 mapped.iter().sum()
}
#[no_mangle]
pub extern "C" fn stream_fused(n:i64,seed:i64,q:i64)->i64 {
 if !valid(n,seed,q){return -1}
 let mut sum=0;
 for i in 0..n{let x=i+seed;if x%4!=0{sum+=x%1024+1}}
 sum
}
#[no_mangle]
pub extern "C" fn graph_scan(n:i64,seed:i64,q:i64)->i64{
 if !valid(n,seed,q){return -1}
 let n=n as usize;let mut m=vec![0i64;n];let mut sum=0;
 for k in 0..q{let e=k+1;let start=((k*73+seed) as usize)%n;m[start]=e;
  for v in 0..n{let root=v/32*32;if v>root&&(m[v-1]==e||m[root]==e){m[v]=e}if m[v]==e{sum+=v as i64+1}}
 }
 sum
}
#[no_mangle]
pub extern "C" fn graph_csr(n:i64,seed:i64,q:i64)->i64{
 if !valid(n,seed,q){return -1}
 let n=n as usize;let mut o=vec![0usize;n+1];
 for v in 0..n{let root=v/32*32;let end=(root+32).min(n);let d=if v==root{end-root-1}else if v+1<end{1}else{0};o[v+1]=o[v]+d}
 let mut ids=vec![0usize;o[n]];let mut m=vec![0i64;n];let mut queue=vec![0usize;n];
 for v in 0..n {for j in o[v]..o[v+1]{ids[j]=v+1+j-o[v]}}
 let mut sum=0;
 for k in 0..q{let e=k+1;let start=((k*73+seed) as usize)%n;m[start]=e;queue[0]=start;let(mut head,mut tail)=(0,1);
  while head<tail{let v=queue[head];head+=1;sum+=v as i64+1;
   for &child in &ids[o[v]..o[v+1]]{if m[child]!=e{m[child]=e;queue[tail]=child;tail+=1}}
  }
 }
 sum
}
