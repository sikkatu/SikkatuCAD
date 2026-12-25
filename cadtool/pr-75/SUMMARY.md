# cadtool on pr-75: failure

- commit: `9c79451cedf046cee12933ceb1d4a67b6032d6a2` Drawings out of PDF pages, walls of foreign plans, snow cases, runs that find their way
- run: https://github.com/sikkatu/SikkatuCAD/actions/runs/51740160032 (attempt 1, event pull_request)
- written: 2026-12-25T06:41:04Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| build (ubuntu-22.04, cadtool-linux-x86_64) | failure | 8.6 | 8. Fetch test fixtures (SHA-256 hard-fail) |
| build (ubuntu-22.04-arm, cadtool-linux-aarch64) | success | 8.9 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.
