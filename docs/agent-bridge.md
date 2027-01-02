# How Vayu connects to agents: choices and open gaps

## The decision

Vayu starts each agent's own program (`codex app-server`, the `acp` mode of Oh My Pi, Antigravity and OpenCode, and Claude Code's `stream-json` mode) and talks to it over standard input and output. Approval requests all go through one broker in the background service.

Two alternatives were considered:

| Option | Why not |
| --- | --- |
| Run `opencode serve` and talk HTTP to it | Another long-running server, its own database, and it only covers OpenCode |
| Implement the full Agent Client Protocol (v1 and v2) | Still changing, and not every agent supports it |

## State, compared with those alternatives

| # | Topic | In Vayu now | State |
| :-: | --- | --- | --- |
| 1 | Keeping and resuming chats | Session files under `sessions/` | Done |
| 2 | Changing the request mid-task | `daemon steer` queues a note; true mid-turn input for Codex is not wired | Partial |
| 3 | Questions with several answers | Cards in chat and on the floating button | Done |
| 4 | Running the agent's file and shell tools ourselves | The agent runs them itself on the same machine | Not planned |
| 5 | Seeing and undoing file changes | Only the raw edit is shown | Planned |
| 6 | Cancelling one tool call | Only the whole turn can be cancelled | Limited |
| 7 | Reconnecting without losing output | Events are kept and replayed (`resume_from_seq`) | Done |
| 8 | Two people answering one approval | First answer wins; requests expire | Done |
| 9 | Remembering "allow always" | `permission_rules.json`, editable in Settings | Done |
| 10 | Switching between plan and build modes | Set when the agent starts | Partial |
| 11 | Changing model during a chat | Codex per turn; others restart | Partial |
| 12 | Commands and skills | Vayu's own skill list | Done |
| 13 | Images and files as input | Staged, but each agent takes them differently | Partial |
| 14 | Passing MCP servers to agents | Not forwarded live | Not planned |
| 15 | Agents starting sub-agents | Use `swarm` instead | Covered elsewhere |
| 16 | Leftover background processes | Each agent has its own process group, which is killed on stop | Done |
| 17 | Very large tool output | Titles and output are shortened in events | Partial |
| 18 | Limiting what an agent can do | Safety rules, approvals and token-protected network access | Done |

## What to do next

1. Send new input into a running Codex turn (`turn/steer`).
2. Switch between plan, build and full-access modes without restarting.
3. Show file changes as diffs, then add undo.
