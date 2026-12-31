const std = @import("std");
const a = std.heap.c_allocator;
fn valid(n: i64, s: i64, q: i64) bool { return n >= 1 and n <= 262144 and s >= 0 and s <= 1000000 and q >= 1 and q <= 4096; }
export fn stream_eager(n0: i64, seed: i64, q: i64) i64 {
    if (!valid(n0,seed,q)) return -1;
    const n:usize=@intCast(n0);
    const input=a.alloc(i64,n) catch return -2; defer a.free(input);
    const selected=a.alloc(i64,n) catch return -2; defer a.free(selected);
    const mapped=a.alloc(i64,n) catch return -2; defer a.free(mapped);
    for(input,0..) |*x,i| x.*=@as(i64,@intCast(i))+seed;
    var k:usize=0; for(input) |x| { if (@rem(x,4)!=0) {selected[k]=x;k+=1;} }
    for(selected[0..k],0..) |x,i| mapped[i]=@rem(x,1024)+1;
    var sum:i64=0; for(mapped[0..k]) |x| {sum+=x;} return sum;
}
export fn stream_fused(n0:i64,seed:i64,q:i64) i64 {
    if (!valid(n0,seed,q)) return -1;
    const n:usize=@intCast(n0); var sum:i64=0;
    for(0..n) |i| {const x=@as(i64,@intCast(i))+seed;if (@rem(x,4)!=0) sum+=@rem(x,1024)+1;} return sum;
}
export fn graph_scan(n0:i64,seed:i64,q0:i64) i64 {
    if (!valid(n0,seed,q0)) return -1;
    const n:usize=@intCast(n0);const q:usize=@intCast(q0);
    const m=a.alloc(usize,n) catch return -2;defer a.free(m);@memset(m,0);var sum:i64=0;
    for(0..q) |k| {const e=k+1;const start=(k*73+@as(usize,@intCast(seed)))%n;m[start]=e;
        for(0..n) |v| {const root=v/32*32;if(v>root and (m[v-1]==e or m[root]==e)) m[v]=e;if(m[v]==e) sum+=@as(i64,@intCast(v))+1;}
    }return sum;
}
export fn graph_csr(n0:i64,seed:i64,q0:i64) i64 {
    if (!valid(n0,seed,q0)) return -1;
    const n:usize=@intCast(n0);const q:usize=@intCast(q0);
    const o=a.alloc(usize,n+1) catch return -2;defer a.free(o);o[0]=0;
    for(0..n) |v| {const root=v/32*32;const end=@min(root+32,n);const d:usize=if(v==root) end-root-1 else if(v+1<end) 1 else 0;o[v+1]=o[v]+d;}
    const ids=a.alloc(usize,o[n]) catch return -2;defer a.free(ids);
    const m=a.alloc(usize,n) catch return -2;defer a.free(m);@memset(m,0);
    const queue=a.alloc(usize,n) catch return -2;defer a.free(queue);
    for(0..n) |v| {for(o[v]..o[v+1]) |j| ids[j]=v+1+j-o[v];}
    var sum:i64=0;
    for(0..q) |k| {const e=k+1;const start=(k*73+@as(usize,@intCast(seed)))%n;m[start]=e;queue[0]=start;var head:usize=0;var tail:usize=1;
        while(head<tail) {const v=queue[head];head+=1;sum+=@as(i64,@intCast(v))+1;
            for(ids[o[v]..o[v+1]]) |child| {if(m[child]!=e){m[child]=e;queue[tail]=child;tail+=1;}}
        }
    }return sum;
}
