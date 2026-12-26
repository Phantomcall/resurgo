"""watch.py <seconds> <name>: disk traffic, unwritten data and slow small writes on the host; kernel stacks during a stall. Run with sudo."""
import os,sys,time,threading,glob,collections
end=time.time()+int(sys.argv[1]);out=open(f"/home/boxd/lab/out/watch-{sys.argv[2]}","w",buffering=1);began=None
say=lambda *w:print(time.strftime("%T",time.gmtime()),*w,file=out)
def small():
    global began
    while time.time()<end:
        began=time.time();f=os.open("/home/boxd/lab/.w",os.O_CREAT|os.O_WRONLY|os.O_TRUNC);os.write(f,b"x");os.fsync(f);os.close(f);ms=(time.time()-began)*1000;began=None
        if ms>200:say(f"SMALL WRITE {ms:.0f} ms")
        time.sleep(.2)
threading.Thread(target=small,daemon=True).start()
def disk():
    p=next(l.split() for l in open("/proc/diskstats") if l.split()[2]=="vda");return [int(x) for x in p[3:]]
def stacks():
    c=collections.Counter()
    for t in glob.glob("/proc/[0-9]*/task/[0-9]*"):
        try:
            if open(t+"/stat").read().rsplit(")",1)[1].split()[0]!="D":continue
            who=open(t+"/comm").read().strip();cmd=open(t+"/cmdline").read().split("\0");who+=":"+cmd[2] if "qemu" in cmd[0] else ""
            c[who+" < "+" < ".join(l.split()[-1].split("+")[0] for l in open(t+"/stack").read().splitlines()[:9])]+=1
        except (OSError,IndexError):pass
    return c
a=disk();t=time.time();last=0
while time.time()<end:
    time.sleep(1);b=disk();now=time.time();d=[y-x for x,y in zip(a,b)];s=now-t;m={l.split(":")[0]:int(l.split()[1])//1024 for l in open("/proc/meminfo") if l.startswith(("Dirty","Writeback:"))}
    say(f"write {d[6]*512/1e6/s:.0f} MB/s {d[4]/s:.0f}/s wait {d[7]/max(1,d[4]):.0f} ms | read {d[2]*512/1e6/s:.0f} MB/s | discard {d[13]*512/1e6/s:.0f} MB/s {d[11]/s:.0f}/s | flush {d[15]/s:.0f}/s {d[16]/max(1,d[15]):.0f} ms | inflight {b[8]} | dirty {m['Dirty']} MB writeback {m['Writeback']} MB")
    a,t=b,now
    if began and now-began>.7 and now-last>1.5:
        last=now;say(f"  stuck for {now-began:.1f} s")
        for w,n in stacks().most_common(12):say("   ",n,w)
