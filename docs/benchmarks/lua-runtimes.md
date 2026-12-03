# Lua runtimes

Median of 5 runs per workload, in milliseconds, from `astral bench-lua` on the build machine. Pluto 0.13.3 is built with `-O2` as in the app; Luau runs with `luau -O2`. The ratio is Pluto time over Luau time, so below 1 means Pluto is faster.

| workload | Pluto | Luau | ratio |
| --- | --- | --- | --- |
| calls | 48.9 | 69.8 | 0.70x |
| strings | 173.7 | 120.5 | 1.44x |
| tables | 698.5 | 575.1 | 1.21x |
| patterns | 48.8 | 49.4 | 0.99x |
| json | 253.8 | 135.1 | 1.88x |
| plugin | 190.6 | 145.8 | 1.31x |
