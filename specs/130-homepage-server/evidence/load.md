# Speed, memory and size (T034)

**Result: one required row misses.** The uncompressed script's median is
0.27 ms against nginx's 0.23 ms (nginx's rounds: 0.21 to 0.24). Every other
required row, the memory and the size are within the limit. By T034's rule a
miss blocks the switch until the owner decides.

**Accepted by the owner on 2026-12-31**: anything under a second is fine. The
switch is not blocked.

Measured 2026-12-31 with `scripts/check-homepage-load.mjs`, both images built
from the same commit. The machine was not quiet: load average 9 to 15 from
other work. Rounds alternate between the two servers so that it falls on both.

## Method

- Both containers on cores 0 to 3, the load on cores 8 to 15, over loopback.
- Both asked the same number of times a second; six alternating rounds of
  600 ms for each row. A late answer also counts against the one after it.
- A row passes when the median of our rounds is at most nginx's median plus
  the spread of nginx's own rounds.
- Memory is the container's, without file pages the kernel can drop.

**The method changed after the first runs missed.** Those asked again as soon
as an answer arrived, so each server was under a different load. SC-007 says
"under the same load", so the rule now applies at a fixed rate. The old
measure stays in the tables as "flat out" and is not flattering: there nginx
still sends large files 1.5 to 2 times as fast.

## The run that counts

cores 0-3, 6 rounds of 600 ms each, times in ms

| Request | Size | Asked a second | | nginx | ours | nginx's rounds | ours' rounds | |
|---|---|---|---|---|---|---|---|---|
| homepage | gzip 1 KB | 6000 | p50 | 0.18 | 0.08 | 0.16 to 0.18 | 0.08 to 0.09 | ok |
| homepage | gzip 1 KB | 6000 | p95 | 0.62 | 0.18 | 0.50 to 0.70 | 0.15 to 0.27 | ok |
| homepage, not changed | gzip 1 KB | 6000 | p50 | 0.09 | 0.08 | 0.08 to 0.10 | 0.08 to 0.09 | ok |
| homepage, not changed | gzip 1 KB | 6000 | p95 | 0.23 | 0.22 | 0.18 to 0.30 | 0.18 to 0.32 | ok |
| script, brotli | br 81 KB | 4000 | p50 | 0.15 | 0.17 | 0.14 to 0.17 | 0.16 to 0.20 | ok |
| script, brotli | br 81 KB | 4000 | p95 | 0.57 | 0.44 | 0.28 to 0.71 | 0.38 to 1.08 | ok |
| script, plain | plain 294 KB | 2000 | p50 | 0.23 | 0.27 | 0.21 to 0.24 | 0.25 to 0.27 | SLOWER |
| script, plain | plain 294 KB | 2000 | p95 | 0.71 | 0.91 | 0.48 to 0.87 | 0.75 to 0.98 | ok |
| engine, brotli | br 5112 KB | 80 | p50 | 2.42 | 2.61 | 2.22 to 2.79 | 2.34 to 2.85 | ok |
| engine, brotli | br 5112 KB | 80 | p95 | 5.10 | 5.52 | 3.85 to 5.53 | 4.24 to 6.32 | ok |
| map | plain 1908 KB | 200 | p50 | 0.89 | 1.03 | 0.72 to 0.95 | 0.93 to 1.16 | ok |
| map | plain 1908 KB | 200 | p95 | 2.05 | 2.60 | 1.20 to 2.31 | 1.60 to 2.82 | ok |
| /gh/repo | gzip 0 KB | 6000 | p50 | 0.20 | 0.23 | 0.19 to 0.25 | 0.20 to 0.25 | ok |
| /gh/repo | gzip 0 KB | 6000 | p95 | 0.88 | 0.90 | 0.53 to 0.97 | 0.43 to 1.04 | ok |

| Flat out, answers a second | nginx | ours |
|---|---|---|
| homepage | 33790 | 138920 |
| homepage, not changed | 86885 | 135515 |
| script, brotli | 42395 | 28608 |
| script, plain | 16340 | 9990 |
| engine, brotli | 1045 | 618 |
| map | 3250 | 1605 |
| /gh/repo | 27970 | 31665 |

| | nginx | ours | |
|---|---|---|---|
| image size | 237.3 MB | 185.4 MB | ok |
| memory at start | 8.2 MB | 4.0 MB | ok |
| peak memory under load (limit 64) | 20.0 MB | 22.2 MB | ok |
| of which the program's own | 5.4 MB | 12.2 MB | ok |

check-homepage-load: over the limit: script, plain p50

"Homepage, not changed" and the map are extra rows, not in the quickstart.

## Why large files are slower

nginx uses `sendfile`: the kernel sends the file's pages without copying
them. Our server, like most, copies them into the socket. With `sendfile` off
in nginx and nothing else changed (`--no-sendfile`), nginx's advantage goes:

cores 0-3, 6 rounds of 600 ms each, times in ms

| Request | Size | Asked a second | | nginx | ours | nginx's rounds | ours' rounds | |
|---|---|---|---|---|---|---|---|---|
| homepage | gzip 1 KB | 6000 | p50 | 0.18 | 0.08 | 0.16 to 0.19 | 0.08 to 0.09 | ok |
| homepage | gzip 1 KB | 6000 | p95 | 0.63 | 0.26 | 0.39 to 0.70 | 0.15 to 0.37 | ok |
| homepage, not changed | gzip 1 KB | 6000 | p50 | 0.09 | 0.09 | 0.08 to 0.09 | 0.08 to 0.09 | ok |
| homepage, not changed | gzip 1 KB | 6000 | p95 | 0.26 | 0.43 | 0.17 to 0.42 | 0.20 to 0.67 | ok |
| script, brotli | br 81 KB | 4000 | p50 | 0.20 | 0.16 | 0.19 to 0.21 | 0.16 to 0.17 | ok |
| script, brotli | br 81 KB | 4000 | p95 | 0.65 | 0.51 | 0.59 to 0.76 | 0.50 to 0.57 | ok |
| script, plain | plain 294 KB | 2000 | p50 | 0.34 | 0.25 | 0.31 to 0.39 | 0.23 to 0.25 | ok |
| script, plain | plain 294 KB | 2000 | p95 | 0.96 | 0.67 | 0.71 to 1.21 | 0.61 to 0.78 | ok |
| engine, brotli | br 5112 KB | 80 | p50 | 4.15 | 2.65 | 3.41 to 4.31 | 2.23 to 3.17 | ok |
| engine, brotli | br 5112 KB | 80 | p95 | 5.47 | 4.80 | 4.77 to 6.03 | 3.29 to 5.74 | ok |
| map | plain 1908 KB | 200 | p50 | 1.48 | 1.06 | 1.32 to 1.55 | 0.98 to 1.11 | ok |
| map | plain 1908 KB | 200 | p95 | 2.86 | 2.47 | 2.36 to 2.96 | 2.28 to 2.83 | ok |
| /gh/repo | gzip 0 KB | 6000 | p50 | 0.21 | 0.19 | 0.19 to 0.22 | 0.17 to 0.23 | ok |
| /gh/repo | gzip 0 KB | 6000 | p95 | 0.75 | 0.68 | 0.50 to 0.81 | 0.41 to 0.78 | ok |

| Flat out, answers a second | nginx | ours |
|---|---|---|
| homepage | 33585 | 138730 |
| homepage, not changed | 86478 | 135623 |
| script, brotli | 25610 | 29655 |
| script, plain | 10920 | 10633 |
| engine, brotli | 648 | 648 |
| map | 1765 | 1780 |
| /gh/repo | 27343 | 39495 |

| | nginx | ours | |
|---|---|---|---|
| image size | 237.3 MB | 185.4 MB | ok |
| memory at start | 7.0 MB | 4.3 MB | ok |
| peak memory under load (limit 64) | 16.9 MB | 22.7 MB | ok |
| of which the program's own | 5.3 MB | 12.2 MB | ok |

check-homepage-load: within every limit

Our HTTP library has no `sendfile`, so closing this would mean serving files
outside it. Two things limit what it costs a visitor: every current browser
accepts brotli and never asks for the uncompressed script, and the difference
is hundredths of a millisecond where a network takes tens of milliseconds.

## Before this

- Without `src/memory.rs`, flat out, every row but `/gh/repo` was two to
  three times slower than nginx.
- With it, at a fixed rate, before it also answered returning visitors'
  tags, these missed: homepage not changed (both), the uncompressed script
  (both), the engine's p95 and the map's p50. Only the first was then
  changed; the engine and the map now pass within the noise, and are close.

cores 0-3, 6 rounds of 600 ms each, times in ms

| Request | Size | Asked a second | | nginx | ours | nginx's rounds | ours' rounds | |
|---|---|---|---|---|---|---|---|---|
| homepage | gzip 1 KB | 6000 | p50 | 0.17 | 0.08 | 0.16 to 0.18 | 0.08 to 0.09 | ok |
| homepage | gzip 1 KB | 6000 | p95 | 0.39 | 0.21 | 0.34 to 0.45 | 0.16 to 0.24 | ok |
| homepage, not changed | gzip 1 KB | 6000 | p50 | 0.09 | 0.16 | 0.08 to 0.09 | 0.14 to 0.18 | SLOWER |
| homepage, not changed | gzip 1 KB | 6000 | p95 | 0.20 | 0.37 | 0.14 to 0.30 | 0.27 to 0.56 | SLOWER |
| script, brotli | br 81 KB | 4000 | p50 | 0.15 | 0.16 | 0.13 to 0.15 | 0.15 to 0.17 | ok |
| script, brotli | br 81 KB | 4000 | p95 | 0.38 | 0.44 | 0.30 to 0.40 | 0.39 to 0.47 | ok |
| script, plain | plain 294 KB | 2000 | p50 | 0.20 | 0.26 | 0.20 to 0.21 | 0.22 to 0.27 | SLOWER |
| script, plain | plain 294 KB | 2000 | p95 | 0.55 | 0.76 | 0.36 to 0.57 | 0.47 to 0.78 | SLOWER |
| engine, brotli | br 5112 KB | 80 | p50 | 2.15 | 2.33 | 1.96 to 2.19 | 2.22 to 2.83 | ok |
| engine, brotli | br 5112 KB | 80 | p95 | 3.26 | 4.45 | 2.85 to 3.43 | 3.42 to 6.39 | SLOWER |
| map | plain 1908 KB | 200 | p50 | 0.78 | 0.91 | 0.73 to 0.81 | 0.83 to 0.99 | SLOWER |
| map | plain 1908 KB | 200 | p95 | 1.31 | 1.74 | 1.07 to 1.60 | 1.58 to 1.84 | ok |
| /gh/repo | gzip 0 KB | 6000 | p50 | 0.22 | 0.24 | 0.18 to 0.25 | 0.19 to 0.25 | ok |
| /gh/repo | gzip 0 KB | 6000 | p95 | 0.82 | 0.81 | 0.39 to 0.89 | 0.36 to 0.96 | ok |

| Flat out, answers a second | nginx | ours |
|---|---|---|
| homepage | 33728 | 139163 |
| homepage, not changed | 86608 | 38953 |
| script, brotli | 40455 | 26545 |
| script, plain | 18928 | 10825 |
| engine, brotli | 1308 | 690 |
| map | 3773 | 1930 |
| /gh/repo | 25500 | 33963 |

| | nginx | ours | |
|---|---|---|---|
| image size | 237.3 MB | 185.4 MB | ok |
| memory at start | 7.6 MB | 4.5 MB | ok |
| peak memory under load (limit 64) | 18.8 MB | 26.9 MB | ok |
| of which the program's own | 5.4 MB | 13.8 MB | ok |

check-homepage-load: over the limit: homepage, not changed p50, homepage, not changed p95, script, plain p50, script, plain p95, engine, brotli p95, map p50
