# Documentation

Project knowledge lives as linked nodes managed by [oxispec](https://github.com/alexrgb/oxispec). Nodes are Markdown files; IDs are random (`REQ-AUTH-ZDDT`) so parallel branches do not clash.

| Where | What |
|---|---|
| [`docs/data-model.md`](data-model.md) | Every database entity and its columns |
| [`docs/messages.md`](messages.md) | Input shapes, the queue envelope and message formats |
| [`docs/protocol.md`](protocol.md) | The wire format (generated) |
| `docs/adr/` | Architecture decision records: why the architecture is what it is |
| `docs/requirements/<domain>/` | Requirements with scenarios (domains: protocol, collect, tracker, privacy, auth, metrics) |
| `docs/test-plans/` | Test plans and which requirements and risks they cover |
| `docs/risks/` | Risk register |
| `docs/debt/` | Known shortcuts and deferred decisions |

Useful commands (run from the repository root):

```bash
oxispec check          # structural checks
oxispec status         # summary
oxispec coverage       # requirements without implementation or tests
oxispec show REQ-AUTH-ZDDT
oxispec risks          # risk register, most serious first
```

Tests and code reference requirements with `spec:` and `verifies:` comments (see `oxispec trace`).
