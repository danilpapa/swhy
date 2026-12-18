# Recorded E8 responses

Public REST responses collected 2026-12-18. Only relevant fields and description excerpts are retained. User profiles, headers and credentials are omitted. These are HTTP fixtures, separate from the Signal-iOS evaluation sample.

| File | Source |
|---|---|
| pulls.json | [Signal-iOS commit 762f5065](https://api.github.com/repos/signalapp/Signal-iOS/commits/762f5065f189d2d63c56acc816ef90851ffb8928/pulls) |
| pulls4055.json | [Signal-iOS PR 4055](https://github.com/signalapp/Signal-iOS/pull/4055) |
| issue4048.json | [Signal-iOS issue 4048](https://api.github.com/repos/signalapp/Signal-iOS/issues/4048) |
| jira2.json | [Apache HADOOP-2](https://issues.apache.org/jira/rest/api/2/issue/HADOOP-2) |
| jira3.json | [Atlassian FRGE-1](https://ecosystem.atlassian.net/rest/api/3/issue/FRGE-1) |

The tests replay these bodies on loopback under the fixture commit SHA and Jira key FXIOS-12345. GraphQL 401 is simulated to exercise the GitHub REST fallback. The successful GraphQL case uses a synthetic response in the separate github test.
