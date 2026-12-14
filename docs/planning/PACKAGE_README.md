# Uranium Remote

**Private Windows remote desktop and technical-support application**

- Platform: Windows 10/11
- Connectivity: LAN and Internet
- Initial development budget: ₱0
- Intended use: personal administration and authorized computer-repair/customer support
- Status: Planning and technical validation; implementation has not been authorized by this package

## Package contents

| File | Purpose |
|---|---|
| `PROJECT_CONTEXT.md` | Persistent context and working rules for Claude |
| `MASTER_DEVELOPMENT_PROMPT.md` | Initial prompt for Claude's readiness review |
| `PROJECT_CHARTER.md` | Project purpose, scope, stakeholders, and governance |
| `SRS.md` | Functional and non-functional requirements |
| `ARCHITECTURE.md` | Proposed system architecture and technical decisions |
| `DATABASE.md` | Initial logical data model |
| `API.md` | Proposed REST and signaling contracts |
| `SECURITY.md` | Security, privacy, authorization, and threat controls |
| `SPRINT_PLAN.md` | Phased roadmap and initial backlog |

## Important status notice

The technology stack and architecture in this package are **proposals**, not validated implementation decisions. Claude must perform a technical readiness review and report risks, dependencies, and proof-of-concept needs before implementation.

No cloud service, paid hosting, paid license, or external service is approved for initial development. Local development should use free tools and services. Do not represent the 10+ simultaneous-session target or latency targets as proven until measured.

## Getting started

1. Create a private Git repository named `uranium-remote`.
2. Add this package's Markdown files to a `docs/` directory (or add `PROJECT_CONTEXT.md` to Claude Project Instructions).
3. Start a Claude Project named **Uranium Remote**.
4. Add the documentation to Project Knowledge.
5. Paste `MASTER_DEVELOPMENT_PROMPT.md` into a new project chat.
6. Review Claude's readiness report.
7. Approve the architecture and Sprint 1 explicitly before asking Claude to implement anything.

## Product-owner authority

The Product Owner makes final decisions about scope, priorities, architecture, releases, and acceptance. Claude may recommend changes but must not silently change approved requirements.
