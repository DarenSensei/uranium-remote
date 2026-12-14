# Contributing to Uranium Remote

## Branching

- `main` is always buildable. Nothing is committed to `main` that fails `npm run check`.
- Work happens on short-lived branches named `<type>/<task-id>-<short-name>`, for example `feat/UR-S1-08-dashboard`.
- Types: `feat`, `fix`, `docs`, `chore`, `test`, `refactor`, `spike`.
- Merge to `main` through a pull request once the private GitHub remote exists. The Product Owner reviews and accepts.

## Commit messages

```
<type>(<scope>): <summary in imperative mood>

<optional body: what and why>

Refs: <task id, e.g. UR-S1-08>
```

## Before every commit

Run from `apps/desktop`:

```powershell
npm run check   # TypeScript type-check, Vitest unit tests, cargo test
```

## Rules carried over from the project instructions

- No code for a feature before the Product Owner approves its sprint.
- Never commit secrets, certificates or `.env` files.
- Never claim a test or build passed unless it was run and its output recorded.
- Pin dependency versions and check licenses before adding a dependency.
- Keep `docs/` in step with the code.
- Proof-of-concept code lives in `spikes/` (git-ignored) until approved.
