"""Run the perf-test binary in a fresh test profile. Requires psutil."""
import subprocess,time,psutil,json,statistics
from pathlib import Path
p=subprocess.Popen(["target/release/Vexel.exe"])
root=psutil.Process(p.pid)
log=Path("target")/f"test-profile-{p.pid}"/"smoke.log"
seen=set()
print('tabs elapsed_ms rss_MiB cpu_percent_of_one_core',flush=True)
while p.poll() is None:
    time.sleep(.25)
    if not log.exists(): continue
    for line in log.read_text(encoding="utf8").splitlines():
        if '"bench"' not in line: continue
        event=json.loads(line)
        n=event['n']
        if n in seen:continue
        seen.add(n)
        time.sleep(1.5)
        samples=[]
        times={}
        for i in range(10):
            mem=cpu=0
            for proc in [root]+root.children(recursive=True):
                try:
                    t=proc.cpu_times()
                    now=t.user+t.system
                    cpu+=now-times.get(proc.pid,now)
                    times[proc.pid]=now
                    mem+=proc.memory_info().rss
                except psutil.Error:pass
            samples.append((mem/1048576,cpu,time.monotonic()))
            time.sleep(.5)
        print(n,round(event['ms']),round(statistics.median(x[0] for x in samples),1),round(sum(x[1] for x in samples)*100/(samples[-1][2]-samples[0][2]),1),flush=True)
raise SystemExit(p.returncode)
