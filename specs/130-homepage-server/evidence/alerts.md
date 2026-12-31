# Alerts and panels on both servers (T031, SC-005)

Rehearsed 2026-12-31 on this machine with Prometheus 3.17.0, Loki 3.7.11 and
the rule files and dashboard of this checkout, unchanged. The alerts' own
waiting times were kept.

Each image ran beside a stand-in GitHub, on a Docker network with no way out.
A script asked for `/` and `/gh/repo` about four times a second and sent each
line of the container's output to Loki with the labels the cluster gives it.
Targets carried the cluster's namespace and job.

## Alerts

Times are minutes after the change that caused it. Prometheus read the server
every 30 seconds.

| Alert | Change | nginx image | Our image |
|-------|--------|-------------|-----------|
| `ThunderForgeLandingDown` | healthy for 2.5 minutes | silent | silent |
| | server stopped | fired at 2.7 | fired at 2.4 |
| | server started again | cleared at 1.0 | cleared at 0.5 |
| | nothing reports at all | fired at 3.5 | fired at 3.0 |
| `ThunderForgeLanding5xx` | healthy for 3.5 minutes | silent | silent |
| | about 5 % of requests fail | fired at 11.4 | fired at 11.3 |
| | GitHub answers again | cleared at 5.0 | cleared at 5.0 |

The failing requests were `/gh/stargazers` pages the server had never fetched,
with GitHub answering 500: nginx passes the 500 on, ours answers 502
([research R4](../research.md)). `/gh/repo` kept its last good answer on both.

## Panels

Every query of the Landing dashboard was run as an instant query on each
image, once while healthy and once while failing.

| Row | nginx image | Our image |
|-----|-------------|-----------|
| Server (up, requests per second, connections) | all have data | all have data |
| Access log (status, bytes, path, cache) | all have data | all have data |
| Visitors | all have data | all have data |

- The visitor panels do not depend on the server. They were given two rounds of
  made-up browser events, so this shows that the queries work, not that
  browsers send the events. In the failing round three of them were empty,
  because their windows are shorter than the time since the last event.
- With five idle connections held open, "open" read 6 on nginx and 5 on ours.
  nginx counts the exporter's own connection.
- For a page never fetched while GitHub fails, the cache panel shows `STALE` on
  nginx and `MISS` on ours.
- Our server's own messages went to Loki too. They have no status, and no panel
  counted them.

Not covered: delivery from Alertmanager, and Alloy itself, whose place the
script took.
