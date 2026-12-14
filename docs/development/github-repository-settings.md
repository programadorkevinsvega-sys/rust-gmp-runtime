# GitHub repository settings required by the PR integration policy

The repository integration currently has read access to branch-protection/ruleset endpoints only; it cannot mutate repository administration settings. A repository administrator must apply and verify the settings below in **Settings → Rules → Rulesets** (preferred) or **Settings → Branches → Branch protection rules**.

## Required ruleset for `main`

Create an active branch ruleset targeting `main`:

- Require a pull request before merging.
- Require at least **1 approval** from someone other than the PR author.
- Dismiss stale approvals when new commits are pushed.
- Require approval of the most recent reviewable push.
- Require all conversations to be resolved.
- Require branches to be up to date before merging.
- Require status checks to pass before merging. Add the exact check name **PR ancestry and change governance** from workflow **Pull request governance**, plus the required project CI checks (formatting, forbidden patterns, architectural boundaries, formal gate, Clippy, tests, documentation, and required benchmark/evidence gates).
- Do not allow bypassing these requirements for ordinary actors. Keep bypass limited to explicitly designated repository administrators/bots where operationally necessary.
- Block force pushes and branch deletion.
- Do not enable automatic merging around failing or pending required checks.

## Required review ownership

Add a repository-owned CODEOWNERS file only after the maintainers/team slug is confirmed. Require review from the actual maintainers responsible for runtime architecture, unsafe/ABI, CI and benchmark changes. Do not invent a team slug or use an unverified account as owner.

## Required labels

Create the label `policy-exception-approved` (neutral color). It is required by the governance workflow when a PR removes or renames files under `tests/`, `benches/`, `.github/workflows/`, `scripts/`, or `docs/adr/`. The workflow additionally requires a non-author approval on the exact current head SHA and a non-empty `## Approved removals` rationale.

## Verification record

After applying the ruleset, record:
- ruleset name and ID;
- target branch pattern;
- exact required status-check contexts;
- approval and stale-review settings;
- bypass actors;
- a screenshot or API response proving the ruleset is active.

A workflow check is not a substitute for branch protection: GitHub only prevents merges when the check is explicitly configured as required in the active ruleset.
