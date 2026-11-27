# Streaming report tool

Summarises a `VICTORY_DSTORAGE_LOG` file (DirectStorage request log) by time bucket: reads, MB, queue/service/total latency, the title's enqueue-to-submit delay and our scheduler's submit-to-start delay. Save the code below as `stream-report.py` and run `python -I stream-report.py <stream.log> 10`.

```python
"""Summarises a VICTORY_DSTORAGE_LOG file (DirectStorage streaming log).

Usage: python -I stream-report.py <stream.log> [bucket_seconds]

Lines (tab-separated, times in ms since the Unix epoch):
  R queue seq file offset source_bytes dest_bytes options enqueued submitted started done hresult
  S array seq enqueued written      (a status entry the title waits on)
  P array written seen              (the title's first look at it after)
  F file kept
  M time costs
Per time bucket: requests, MB read, waits from enqueue to start (queueing),
start to done (service), enqueue to done (what the title waits for), and
how long status entries waited before the title saw them.
"""
import sys


def pct(values, p):
    if not values:
        return 0.0
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))]


def main():
    path = sys.argv[1]
    bucket_s = float(sys.argv[2]) if len(sys.argv) > 2 else 10.0
    reads, statuses, peeks = [], [], []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            try:
                if p[0] == "R" and len(p) >= 13:
                    reads.append({
                        "queue": int(p[1]), "dest": int(p[6]),
                        "enq": int(p[8]), "sub": int(p[9]), "start": int(p[10]), "done": int(p[11]),
                        "fail": p[12] != "0",
                    })
                elif p[0] == "S" and len(p) >= 5:
                    statuses.append((int(p[3]), int(p[4])))
                elif p[0] == "P" and len(p) >= 4:
                    peeks.append((int(p[2]), int(p[3])))
            except ValueError:
                continue
    if not reads:
        print("no R lines")
        return
    t0 = min(r["enq"] or r["start"] for r in reads)
    print(f"{len(reads)} reads, {sum(r['dest'] for r in reads) / 1e6:.0f} MB, "
          f"{sum(r['fail'] for r in reads)} failed, {len(statuses)} status entries, span "
          f"{(max(r['done'] for r in reads) - t0) / 1000:.0f} s")
    print("bucket_s  reads    MB   MB/s | queue p50/p95/max ms | service p50/p95 | total p50/p95/max | status->seen p95 | enq->sub p95 | sub->start p50/p95")
    buckets = {}
    for r in reads:
        buckets.setdefault(int((r["done"] - t0) / 1000 / bucket_s), []).append(r)
    st = {}
    for enq, written in statuses:
        st.setdefault(int((written - t0) / 1000 / bucket_s), []).append(written - enq)
    seen = {}
    for written, at in peeks:
        seen.setdefault(int((at - t0) / 1000 / bucket_s), []).append(at - written)
    for b in sorted(buckets):
        rs = buckets[b]
        q = [r["start"] - r["enq"] for r in rs if r["enq"]]
        s = [r["done"] - r["start"] for r in rs]
        t = [r["done"] - r["enq"] for r in rs if r["enq"]]
        mb = sum(r["dest"] for r in rs) / 1e6
        sv = seen.get(b, [])
        es = [r["sub"] - r["enq"] for r in rs if r["enq"] and r["sub"]]
        ss = [r["start"] - r["sub"] for r in rs if r["sub"]]
        print(f"{b * bucket_s:7.0f} {len(rs):6d} {mb:6.0f} {mb / bucket_s:6.1f} | "
              f"{pct(q, .5):5.0f} {pct(q, .95):6.0f} {max(q, default=0):6.0f} | "
              f"{pct(s, .5):5.0f} {pct(s, .95):6.0f} | "
              f"{pct(t, .5):5.0f} {pct(t, .95):6.0f} {max(t, default=0):6.0f} | {pct(sv, .95):6.0f} | {pct(es, .95):6.0f} | {pct(ss, .5):5.0f} {pct(ss, .95):6.0f}")


if __name__ == "__main__":
    main()
```
