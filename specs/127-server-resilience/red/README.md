# Red and green logs (spec 127)

Every "test first" task in `../tasks.md` writes its test, runs it before the
fix and keeps that run here as `<task id>-red.log`, then runs it again once
the fix is in and keeps `<task id>-green.log` beside it. A red may be a
compile failure against an API that does not exist yet, or a test binary
killed by a stack overflow (that is the bug). A test that was green before
its fix means the finding was wrong; the commit and research.md say so.

Other logs: `T020-engine-abort.log` (the wasm engine still aborts),
`T021-green.log` / `T021-abort-red.log` (the release-profile probe with the
unwinding and the aborting profile), `T028-budgets-on.log` (the server's
test suite with the database session budgets on).

Logs are trimmed to the lines that show the result (the command, the test
names and the outcome), not whole build output.

This directory is `red/`, not `logs/` as the tasks first said: the
repository's `.gitignore` ignores every `logs` directory and every
`*.log` except `specs/*/red/*.log` (spec 126's convention), so green and
measurement logs live here too.
