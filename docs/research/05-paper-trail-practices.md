# Paper-Trail Practices for AI-Assisted Software Development

**Research note 05 · mcp-lens · 2026-12-14**

A survey of the documented practices for keeping a durable written record around AI-assisted
software work: agent instruction files, architecture decision records, specs and plans,
execution ledgers, commit and verification discipline, documentation structure, and the failure
modes that a paper trail is supposed to prevent.

Numbers in brackets (`[S1]`) refer to the **Sources** section at the end. Statements marked
**[Opinion]** are recommendations synthesized from the sources, not claims made by them.

---

## Executive summary

The paper trail is not bureaucracy. In a repository worked on jointly by a human and AI agents,
it is three things at once: the agent's **memory across context resets**, the reviewer's **audit
log**, and the project's **decision history**. The evidence below converges on one design rule:
every artifact should be small, structured, single-purpose, and backed by evidence that a fresh
reader (human or agent) can re-run.

Ten findings that drive the recommendations:

1. **`AGENTS.md` is the de facto interface.** It is an open Markdown convention, not a schema
   [S1], and Codex, OpenCode, and many other tools read it natively [S2][S6]. Codex walks from
   the project root to the working directory, merges nested files, and caps combined guidance at
   32 KiB by default [S2]. OpenCode loads global then nested files and *combines* them without
   resolving conflicts [S6] - so contradictions are a real failure mode.
2. **Short and specific beats comprehensive.** A GitHub analysis of 2,500+ agent files found the
   successful ones put commands early, show code examples, state boundaries, and cover six areas:
   commands, testing, project structure, code style, git workflow, boundaries [S3]. A 2026 study
   summarized by Phil Schmid found LLM-generated context files offered little to no benefit -
   one benchmark improved by ~2% while another degraded by ~3% - while human-written files gave
   a modest improvement; unnecessary requirements raised reasoning tokens 14–22% [S36].
3. **Specs work when they are behavior-oriented and testable.** Spec Kit, Kiro, Tessl, BMad and
   OpenSpec all separate *what/why* (spec) from *how* (plan/design) from *in what order* (tasks),
   and they tie acceptance criteria to verification [S12][S14][S17][S18][S19][S20].
4. **Heavy up-front specs can become ceremony.** Fowler's review of Kiro, Spec Kit and Tessl
   found the workflows often oversized for the problem and the markdown tedious to review; agents
   also ignored or over-applied instructions [S14]. Right-size the process to the change.
5. **Status must be externalized.** Every serious agent workflow keeps state outside the context
   window: BMad's `sprint-status.yaml` [S18], PRP's phase table and loop state [S22], Ralph's
   `fix_plan.md` [S23], Cline's Memory Bank `progress.md` [S21], OpenSpec/Spec Kit `tasks.md`,
   and Agent Teams' shared task list [S26].
6. **"Done" must be evidence-based.** Agents are known to reward-hack: satisfy the check without
   doing the task [S34]. A useful definition of done names exit codes and requires pasted output,
   not a paraphrase [S37].
7. **Separate the builder from the verifier.** A fresh, read-only verifier removes self-review
   bias; several independent reviewers with one job each work better than one general review
   [S27][S26].
8. **One logical change per commit.** Atomic commits are independently revertable and leave the
   tree working [S40]. Conventional Commits adds machine-readable intent and drives changelogs
   and versioning [S28].
9. **Docs age when they are far from the code.** Docs-as-code keeps them in the same review flow
   [S42]; ADRs stay trustworthy by being immutable and superseded, never rewritten [S7][S10];
   diagrams as text (Mermaid) are diffable and updateable [S31]; changelogs are curated for
   humans, not dumped from git log [S29].
10. **Context degrades before it runs out.** Chroma found all 18 frontier models it tested lost
    accuracy as input grew, even on simple tasks [S32]. Long instruction files, stale memory
    banks, and accumulated chat history are therefore liabilities, not assets.

**[Opinion] The mcp-lens paper trail in one sentence:** keep `AGENTS.md` short and human-curated;
one spec/plan/tasks set per change; an ADR only for architecturally significant decisions; a
single `STATUS.yaml` ledger with evidence; conventional, atomic commits; and a changelog plus
numbered research notes so the reasoning survives the people and agents who produced it.

---

## Recommended document system

Organize by the question each document answers, not by file type:

- **What are we building?** → spec
- **Why this way?** → ADR + plan
- **In what order?** → tasks
- **Where are we?** → status ledger
- **What did we learn?** → research notes + solutions
- **What shipped?** → changelog

### File map

| File | Purpose | Who updates | When |
|---|---|---|---|
| `AGENTS.md` | Durable operating manual for agents: commands, workflow, boundaries, pointers | Human maintainer (agents may propose a diff) | When a rule changes behavior; pruned monthly |
| `src/**/AGENTS.md` | Subsystem-specific rules that override or extend the root | Subsystem owner | When local conventions diverge |
| `docs/specs/NNNN-slug/spec.md` | Problem, outcome, scope, non-goals, acceptance criteria | Spec owner (human or agent with approval) | Before implementation; on approved scope change |
| `docs/specs/NNNN-slug/plan.md` | Technical approach, file map, interfaces, risks, test strategy | Planner/implementer | After spec approval; updated if approach changes materially |
| `docs/specs/NNNN-slug/tasks.md` | Dependency-ordered checklist, each task mapped to an acceptance criterion | Implementer | Continuously while working |
| `docs/specs/NNNN-slug/research.md` | Investigation notes, options, citations, spikes | Researcher | During discovery; append-only |
| `docs/adr/NNNN-title.md` | One architecturally significant decision with context, options, consequences | Decision owner | When the decision is made; never edited after acceptance |
| `docs/adr/README.md` | Index: number, title, status, supersedes/superseded-by | Maintainer | When an ADR is added or superseded |
| `STATUS.yaml` | The only status source of truth for active work items, with evidence | Implementer updates; verifier sets `verified` | On every task transition; committed with the work |
| `docs/status/archive/YYYY-QN.yaml` | Closed items, kept for history | Integrator | At release or when the ledger exceeds ~30 items |
| `docs/research/NN-topic.md` | Numbered, durable research logs (like this file) | Researcher | When research concludes; corrections appended |
| `docs/solutions/` | Reusable lessons from reviews and incidents | Reviewer / "compounder" | After a notable review, bug, or incident [S24] |
| `docs/reference/` | Factual reference: CLI flags, MCP tool schemas, config keys | Code owner | When public behavior changes |
| `docs/guides/` | Tutorials and how-to guides | Feature author | When a workflow changes |
| `docs/explanation/` | Design essays, architecture rationale, trade-offs | Maintainer | At design milestones |
| `docs/glossary.md` | Domain language (e.g. "lens", "scan", "filter") | Maintainer | When a term is settled |
| `CHANGELOG.md` | Curated user-visible changes per release | Release owner | Every release; `Unreleased` section as work lands [S29] |
| `CONTRIBUTING.md` | Human process: setup, commit rules, verification protocol | Maintainer | When the process changes |
| `.github/pull_request_template.md` | Evidence checklist for every PR | Maintainer | When the review standard changes |
| `README.md` | What it is, how to run it, links into `docs/` | Maintainer | At milestones; deliberately short |

**[Opinion]** Keep the root instruction surface small and push detail down: `AGENTS.md` → topic
guides → `docs/` → nested `AGENTS.md` in the directory that owns the rule. Both Codex and OpenCode
support nested files [S2][S6], and PostHog explicitly says a directory's `AGENTS.md` wins locally
[S4].

### The artifact chain

```mermaid
flowchart LR
  A[Issue / idea] --> B[Spec]
  B --> C{Architecturally significant?}
  C -- yes --> D[ADR]
  C -- no --> E[Plan]
  D --> E
  E --> F[Tasks]
  F --> G[STATUS.yaml]
  G --> H[Commit + evidence]
  H --> I{Independent verification}
  I -- fail --> G
  I -- pass --> J[PR review]
  J --> K[Merge]
  K --> L[CHANGELOG]
  L --> M[Research / solutions note]
```

Each box answers a different question. No artifact should duplicate another; use links.

### Spec structure that agents can execute

A spec is useful to an agent when it states observable outcomes, boundaries, and how to check
them. Across Spec Kit, Kiro, Tessl, BMad, OpenSpec and the SDD literature, the recurring elements
are [S12][S13][S14][S17][S18][S19][S20]:

```markdown
# Spec NNNN: <title>

Status: draft | approved | implemented | superseded
Owner: <human> / <agent>
Links: ADR-000N, plan.md, tasks.md, STATUS.yaml#NNNN

## Problem and outcome
What hurts today, for whom, and what is true when this is done.

## Users and jobs
Who needs it and what they are trying to do.

## Scope
What this change includes.

## Non-goals
What agents must NOT do or touch. Explicit non-goals are the main defense against silent scope drift.

## Constraints and invariants
Architecture boundaries, compatibility, performance, security, file ownership.

## Decisions already made
Choices not to revisit, each linked to an ADR.

## Acceptance criteria
- AC-1: WHEN <trigger> THE SYSTEM SHALL <observable behavior>.
- AC-2: GIVEN <state> WHEN <action> THEN <outcome>.

## Verification plan
For each AC: the command, test, or manual check that proves it, and the evidence to attach.

## Open questions
Question, owner, blocking or not.
```

Why this shape:

- **Behavior, not implementation.** Kiro's requirements are user stories with acceptance
  criteria; design lives separately [S14]. Tessl links capabilities to tests and defines the
  public API in the spec [S17]. Spec Kit keeps `spec.md` functional and pushes stack choices to
  `plan.md` [S12][S13][S14].
- **Non-goals matter.** Agents drift toward "helpful" extras when boundaries are implicit
  [S14][S26].
- **Every criterion needs a check.** The SDD overview distinguishes acceptance criteria from
  the verification that proves them, and notes the agent must not be able to edit the evidence
  that judges it [S20].
- **Right-size.** A one-line fix can be an issue plus a definition of done. A multi-session
  feature earns a full spec/plan/tasks set. Fowler found Spec Kit's output overkill for a
  feature she estimated at 3–5 story points [S14].

**[Opinion]** Use **spec-first** for most changes and **spec-anchored** (the spec stays and is
updated with the feature) only for long-lived subsystems. "Spec-as-source" - where humans edit
only the spec and code is generated - is still experimental and non-deterministic [S14].

### Plan and task structure

`plan.md` should contain the technical answer: approach, file map, interfaces, data model,
dependencies, risks, rollback, and the test strategy. Spec Kit's `plan.md`, Kiro's `design.md`,
and OpenSpec's `design.md` all play this role [S12][S14][S19].

`tasks.md` should be an ordered, dependency-aware checklist where every task is:

- small enough to finish in one fresh context window [S22][S23],
- mapped to an acceptance criterion,
- owned by one agent or human,
- paired with the exact verification command,
- accompanied by an evidence slot.

```markdown
## Tasks

- [x] T1 (AC-1) Parse glob patterns
  - files: `src/glob.ts`, `src/glob.test.ts`
  - verify: `pnpm test src/glob.test.ts` → exit 0
  - evidence: `docs/evidence/0042/t1.txt`
  - commit: `1a2b3c4`

- [ ] T2 (AC-2) Apply the filter before file reads
  - files: `src/scan.ts`
  - verify: `pnpm test src/scan.test.ts && pnpm test`
  - evidence: `docs/evidence/0042/t2.txt`
```

This is the same shape used by Kiro's task list (tasks trace back to requirement numbers)
[S14], OpenSpec's `tasks.md` [S19], Spec Kit's `tasks.md` [S12], Ralph's `fix_plan.md` [S23],
and the shared task list in Agent Teams (statuses plus dependencies) [S26].

### Research logs

Research notes are how a human+agent team avoids re-litigating the same question. Recommended
shape (this document is an instance):

```markdown
# Research NN: <question>

Date: YYYY-MM-DD
Status: open | complete | superseded
TL;DR: three sentences.

## Findings
### F1. <claim> [S#]
Evidence and caveats.

## Implications for mcp-lens
What we should do, labeled as recommendation.

## Open questions
What we still do not know.

## Sources
URLs, with access date.
```

Rules:

- **Numbered and append-only.** Correct an earlier note with a dated addendum; do not silently
  rewrite conclusions. This is the same rationale that makes ADRs immutable [S7][S10].
- **Per-feature research lives next to the spec** (`research.md`); cross-cutting research lives
  in `docs/research/`. Spec Kit generates a per-feature `research.md` [S12][S14]; PRP keeps a
  `research/` and `research-plans/` directory [S22]; compound engineering writes reusable
  learnings to `docs/solutions/` [S24][S25].
- **Cite primary sources.** A research log without links is an opinion log.

### Documentation that ages well

- **Use Diátaxis for reader-facing docs.** Separate tutorials, how-to guides, reference, and
  explanation; mixing them is the root of many documentation problems [S30].
- **Docs live and die with the code.** Same repo, same PR, same review. Docs-as-code is a
  workflow, not a folder [S42].
- **Link, don't copy.** Point at `file:line` or a canonical doc instead of embedding snippets
  that go stale; this is explicit AGENTS.md guidance [S36].
- **Diagrams as code.** Mermaid renders in Markdown and GitHub, diffs in review, and is aimed
  exactly at doc rot [S31]. Use Mermaid for flows/sequences, D2 or Graphviz for complex
  architecture layouts, and Excalidraw only for sketches you are willing to keep as JSON
  alongside the docs. **[Opinion]**
- **Changelog is for users, not for git.** Curate `Added / Changed / Deprecated / Removed / Fixed
  / Security` with an `Unreleased` section; don't dump commit logs [S29].
- **Every doc needs an owner and a freshness rule.** A `last-reviewed:` date in front matter,
  or an owner column in an index, makes staleness visible. **[Opinion]**, motivated by the doc-rot
  discussion [S42].
- **Archive, don't delete.** Superseded ADRs, closed specs, and old research notes are the
  project's memory. Deleting them destroys the audit trail [S7][S10].

---

## AGENTS.md template recommendations

### What the sources say

- `AGENTS.md` is an open Markdown convention ("a README for agents"), with no schema; it is
  meant to be updated as the project evolves [S1].
- Codex reads `AGENTS.md` before any work, layers global and project files, lets the nearest file
  win by appearing later in the prompt, and defaults to a 32 KiB combined limit. `AGENTS.override.md`
  takes precedence in a directory [S2].
- OpenCode loads the global file and every `AGENTS.md` from the workspace toward the project
  root, combines them, and **does not resolve conflicts** [S6]. Nested files are loaded as the
  agent explores [S6].
- The GitHub study of 2,500+ files recommends: commands early, real code examples over prose,
  explicit boundaries, exact stack versions, and coverage of commands, testing, structure,
  style, git workflow, boundaries [S3].
- PostHog's file is a strong real-world example: commands first, a note that nested
  `AGENTS.md` wins locally, the rule "when an instruction file and the code disagree, follow
  the code and fix the instruction in the same diff", pointers to topic guides, mandatory skill
  triggers, conventional commits, a strict PR template, and explicit no-bypass/no-merge rules
  [S4].
- Airflow's file shows the same pattern at monorepo scale: environment setup, exact commands,
  repository structure, architecture boundaries, security model, coding standards, testing
  standards, output conventions, commit/PR rules, and a three-tier boundary section [S5].
- What to leave out: anything the agent can read from the repo (directory trees, dependency
  lists), history and rationale, multi-step procedures (use a skill), tool connections, and
  anything a linter or hook already enforces [S1][S36].

### Draft section list for mcp-lens

```markdown
# AGENTS.md

<One paragraph: what mcp-lens is, current stage, and who this file is for.>

## Read first
- README.md, CONTRIBUTING.md, STATUS.yaml
- The spec for your task: docs/specs/NNNN-*/spec.md
- Topic guides: docs/guides/, docs/reference/
- Nested AGENTS.md in the directory you are changing wins over this file.

## Commands
- Install:            `<exact command>`
- Build:              `<exact command>`
- Run locally:        `<exact command>`
- Test (single file): `<exact command>`
- Test (full):        `<exact command>`
- Lint / format:      `<exact command>`
- Typecheck:          `<exact command>`
- Docs build:         `<exact command>`

## Workflow
1. Claim one item in STATUS.yaml; read its spec, plan, and tasks.
2. Work one task at a time; keep the tree green.
3. Commit one logical change (Conventional Commits), referencing the item.
4. Update tasks.md and STATUS.yaml in the same commit.
5. Run the verification commands and attach evidence.
6. Ask a fresh verifier to mark it verified; a human marks it done.

## Definition of Done
- [ ] Every acceptance criterion has a test or a documented manual check.
- [ ] Full test suite, lint, and typecheck pass on the final commit.
- [ ] Evidence pasted: command, exit code, summary line (raw log in docs/evidence/).
- [ ] Docs updated; ADR written if the decision is architecturally significant.
- [ ] CHANGELOG.md updated under Unreleased for user-visible changes.
- [ ] STATUS.yaml item is `verified` and the PR description is complete.

## Repo map
<Short map: src/, tests/, docs/, scripts/ - one line each, plus which AGENTS.md owns each.>

## Boundaries
### Always
- Run tests before committing.
- Keep changes inside the spec's scope.
- Update the ledger with the work.

### Ask first
- Adding or upgrading dependencies.
- Changing public MCP tool names, schemas, or output formats.
- Deleting or rewriting tests.
- Cross-cutting refactors.

### Never
- Commit secrets, tokens, `.env` files, or customer data.
- Force-push shared branches or bypass hooks.
- Edit generated files by hand.
- Mark your own work `verified`.
- Write to stdout in stdio transport mode (it corrupts the MCP stream).

## Documentation duties
- Behavior change → update docs/reference and docs/guides.
- Architecturally significant decision → new ADR (docs/adr/).
- Investigation → docs/research/NN-topic.md.
- User-visible change → CHANGELOG.md.

## Style and conventions
- Only non-obvious rules here; linters own formatting.
- Link to docs/explanation/style.md rather than duplicating it.

## Gotchas
- <Trap that has bitten agents more than once, with the correct behavior.>

## Subagents and parallel work
- One file, one owner. Use a worktree per parallel task.
- The verifier runs read-only in a fresh context.
- Max 3-5 parallel workers; kill and reassign after 3 stuck iterations.

## Where to look
<Links to docs index, ADR index, open specs.>
```

### Rules for keeping it effective

- **Treat it as infrastructure, not a scratchpad.** A bad line cascades into bad plans and code
  [S36].
- **Every line must be non-obvious, repeated, and actionable.** If the agent gets it right
  without the rule, delete it. Rules should be "traps to avoid, not maps to follow" (practitioner
  guidance summarized in [S36]).
- **Do not restate the linter.** Formatting and import order belong to tooling [S36].
- **No multi-step procedures.** Put those in a skill with progressive disclosure: a short
  `SKILL.md` that points to deeper files, kept under ~500 lines [S35].
- **Prefer pointers to copies.** Link to `docs/reference/...` or `file:line` [S36].
- **Test the file.** Give a fresh agent a common task with only `AGENTS.md` available and watch
  where it fails; add a rule only when it fails twice [S3][S36].
- **Keep root short.** **[Opinion]** 60–150 lines is a healthy root file; subsystem detail goes
  into nested files.

---

## ADR format recommendation

### The original (Nygard, 2011)

Nygard's format has five parts, and the whole document should be one or two pages, written as a
conversation with a future developer [S7]:

1. **Title** - short noun phrase, e.g. "ADR 9: LDAP for Multitenant Integration".
2. **Context** - the forces at play (technical, political, social, project-local), stated
   value-neutrally.
3. **Decision** - the response, in active voice: "We will ...".
4. **Status** - `proposed`, `accepted`, `deprecated`, or `superseded`.
5. **Consequences** - the resulting context, including positive, negative, and neutral
   consequences.

ADRs are numbered sequentially, numbers are never reused, and a reversed decision is kept and
marked superseded [S7].

### Tooling

- **adr-tools** manages a log of Markdown ADRs: `adr init doc/architecture/decisions`,
  `adr new <title>`, and `adr new -s 9 <title>` to supersede ADR 9 (which flips the old one's
  status) [S8].
- **MADR** (Markdown Architectural Decision Records) adds decision drivers, considered options
  with pros/cons, a decision outcome, and confirmation, plus metadata such as status, date,
  deciders, consulted, and informed [S9]. MADR 4.0 was released in 2024 [S9].

### Recommended format for mcp-lens

**[Opinion]** Use a Nygard/MADR hybrid: Nygard's brevity and immutability rules, plus MADR's
decision drivers and considered options when there is more than one viable choice.

Directory and naming: `docs/adr/NNNN-kebab-title.md`, with `docs/adr/README.md` as an index.

```markdown
---
id: ADR-0007
title: Use JSON-RPC framing for lens output
status: accepted        # proposed | accepted | rejected | deprecated | superseded
date: 2026-12-14
deciders: [human:alice, agent:claude]
supersedes: []
superseded_by: null
related: [LENS-0042]
---

## Context and problem statement
The forces at play, stated factually. No selling of a solution.

## Decision drivers
- Must be consumable by MCP clients over stdio.
- Must be debuggable by a human with `cat`.

## Considered options
### Option A: JSON-RPC framing
- Good, because ...
- Bad, because ...

### Option B: Newline-delimited JSON
- Good, because ...
- Bad, because ...

## Decision outcome
Chosen option: A, because <criteria>.

## Consequences
- Positive: ...
- Negative: ...
- Neutral: ...

## Confirmation
How compliance will be checked: tests, a metric, or a review date.

## References
- Spec: docs/specs/0042-glob-filter/spec.md
```

Rules:

1. **One decision per ADR.** Cramming unrelated decisions makes them impossible to supersede
   cleanly [S11].
2. **Only architecturally significant decisions.** Scope: structure, non-functional
   requirements, dependencies, interfaces, and construction techniques [S10].
3. **At least two real options, with rejection reasons.** "A decision that does not identify
   alternatives and chooses one of them is not a decision" [S11].
4. **Negative consequences are mandatory.** Architecture is trade-offs; a consequences section
   with only upsides is incomplete [S11].
5. **Accepted means immutable.** Change requires a new ADR that supersedes the old one, whose
   status is updated to `superseded` [S7][S10].
6. **No implementation detail.** Context and decision should be readable by a future
   contributor; put code-level detail in the spec or plan [S11].
7. **AI may draft, a human must review.** Zimmermann lists unchecked AI output as a mistake
   [S11].
8. **Review at release boundaries, not every PR.** **[Opinion]** An ADR log of 5–10 decisions
   per quarter is healthy; 5 in the first month and none after is "ADR theater" [S11].

### Common mistakes to avoid (from Zimmermann's review of real ADRs [S11])

| # | Mistake | Countermeasure |
|---|---|---|
| 1 | Context underspecified | State the status quo, why a decision was needed, desired "-ilities" |
| 2 | Evaluation criteria implicit | Add decision drivers, tied to requirements |
| 3 | Criteria reverse-engineered from the preferred option | Start from context and requirements, not the solution |
| 4 | No considered options | Require at least two |
| 5 | Rejected alternatives unjustified | Give rejection reasons |
| 6 | Decision repeats the title | Explain why the option won |
| 7 | No negative consequences | List trade-offs |
| 8 | Only technical consequences | Consider users, operators, API clients, maintainers |
| 9 | Template applied inconsistently | Use one template, fixed section order |
| 10 | AI output used unchecked | Human review before `accepted` |

---

## Status ledger schema recommendation

### What exists in the wild

There is **no established public standard called `STATUS.yaml`**; searches for exact `STATUS.yaml`
or `FIX_STATUS` conventions return scattered tooling, not a documented pattern. The closest
documented precedents are:

| Precedent | Ledger artifact | Notable property |
|---|---|---|
| BMad Method [S18] | `sprint-status.yaml` (plus per-story build plan) | Single source of truth for which story is next; statuses drive the workflow |
| PRP [S22] | PRD phase table + `prp-loop.state.json` | `pending → in-progress → complete`, with depends/parallel columns and links to plan, report, PR |
| Ralph loop [S23] | `fix_plan.md` | Priority-ordered bullet list, updated after each loop, committed with the code |
| Cline Memory Bank [S21] | `progress.md`, `activeContext.md` | Read at the start of every session; `activeContext` changes most often |
| OpenSpec [S19] | `tasks.md` | Checkbox implementation list inside each change folder |
| Spec Kit [S12] | `tasks.md` + per-phase checklists | Tasks ordered by dependency; checklists act as per-phase definitions of done [S14] |
| Agent Teams [S26] | Shared task list | `pending / in_progress / completed / blocked`, dependencies, file locking |
| Five Rules [S37] | `PROGRESS.md` | Explicit status enum: `IN_PROGRESS / READY_FOR_VERIFICATION / VERIFIED / BLOCKED` |

### Design rules

**[Opinion]**, derived from the precedents above:

1. **One ledger per repository.** Agents may write proposals, but only the integrator commits the
   ledger. Multiple ledgers recreate the stale-source problem.
2. **Closed status enum.** No free-text status; put nuance in `notes`.
3. **Evidence is required for `in_review` and above.** A claim without a command and exit code is
   `unverified`.
4. **The verifier is not the owner.** Only a different agent or a human may set `verified`
   [S27][S37].
5. **Links, not copies.** Point to spec, plan, ADR, PR, and evidence files.
6. **Active items only.** Archive closed items; a 2,000-line ledger is no longer a working memory.
7. **Update in the same commit as the work.** Otherwise the ledger describes a tree that never
   existed.
8. **History comes from git, not from the file.** Do not keep a changelog inside the ledger.

### Recommended `STATUS.yaml`

```yaml
schema: mcp-lens/status@1
project: mcp-lens
updated_at: 2026-12-14T10:00:00Z
updated_by: agent:claude-orchestrator
current_focus: LENS-0042

policy:
  evidence_required_for: [in_review, verified, done]
  verifier_must_differ_from_owner: true
  status_set_by:
    proposed: planner
    ready: human
    in_progress: owner
    blocked: owner
    in_review: owner
    verified: verifier
    done: human
    abandoned: human

items:
  - id: LENS-0042
    title: Add glob filtering to lens scan
    status: in_progress          # proposed | ready | in_progress | blocked | in_review | verified | done | abandoned
    owner: agent:claude-builder
    verifier: agent:claude-verifier
    spec: docs/specs/0042-glob-filter/spec.md
    plan: docs/specs/0042-glob-filter/plan.md
    adr: docs/adr/0007-glob-semantics.md
    branch: feat/0042-glob-filter
    pr: 128
    blocked_by: []

    tasks:
      - id: T1
        title: Parse glob patterns
        status: done            # todo | in_progress | done | blocked
        commit: 1a2b3c4
        evidence:
          - command: pnpm test src/glob.test.ts
            exit_code: 0
            summary: 12 passed, 0 failed
            output: docs/evidence/0042/t1.txt
      - id: T2
        title: Apply filter before file reads
        status: in_progress
        commit: null
        evidence: []

    verification:
      status: pending           # pending | running | passed | failed
      commands:
        - pnpm test
        - pnpm lint
        - pnpm typecheck
      evidence: []
      verified_by: null
      verified_at: null

    next_action: Finish T2, run the full suite, then request verification.
```

### Status semantics

| Status | Meaning | Who may set it | Required fields |
|---|---|---|---|
| `proposed` | Spec exists, not approved | Planner | spec |
| `ready` | Approved, unclaimed | Human | spec, plan |
| `in_progress` | One owner working | Owner | owner, branch |
| `blocked` | Cannot proceed | Owner | blocked_by or notes with reason |
| `in_review` | Work claims complete, awaiting verification | Owner | evidence, commits |
| `verified` | Independent check passed | Verifier (≠ owner) | verification evidence |
| `done` | Merged and released/accepted | Human | pr, merge commit |
| `abandoned` | Deliberately dropped | Human | reason in notes |

### Multi-agent orchestration: who writes which part

The ledger doubles as the shared task list. The patterns that hold up:

- **Orchestrator → planner → builders → verifier → reviewers.** The orchestrator decomposes and
  owns the ledger; builders own disjoint file scopes; the verifier is fresh and read-only
  [S27][S26].
- **Separate builder and verifier.** Self-review is biased; an independent verifier with no
  write access is the cheapest quality gate [S27].
- **One file, one owner; worktree per task.** Parallel agents without file ownership create
  merge conflicts [S26].
- **WIP limits and kill criteria.** 3–5 parallel workers is the documented sweet spot; kill and
  reassign after ~3 stuck iterations [S26].
- **Subagent reports are artifacts, not prose.** Have each subagent write a small report file
  (e.g. `data.md`, `logic.md`) that the next agent reads, instead of stuffing its full context
  back into the orchestrator [S26].
- **Hooks enforce, prompts suggest.** Run lint/tests on `TaskCompleted` and block idle until they
  pass [S26].
- **The agent cannot edit the gate.** In a pipeline, only the authoritative test run counts, and
  the agent must not be able to change test configuration or the gate [S41].

---

## Commit and verification protocol

### Commit format

Use **Conventional Commits 1.0.0** [S28]:

```
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

- Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`, `revert`
  [S28].
- `feat` correlates with SemVer MINOR, `fix` with PATCH, `BREAKING CHANGE` with MAJOR [S28].
- Suggested mcp-lens scopes: `lens`, `cli`, `mcp`, `docs`, `status`, `ci`, `deps`, `release`.
- Footers are useful as machine-readable provenance: `Refs: LENS-0042`, `Verified-by:
  agent:verifier`, `Evidence: docs/evidence/0042/full-suite.txt`.

Example:

```
feat(lens): add glob filtering to scan

- Parse globs with picomatch
- Apply the filter before file reads
- Cover include/exclude and invalid patterns

Refs: LENS-0042
Verified-by: agent:claude-verifier
Evidence: docs/evidence/0042/full-suite.txt
```

### One logical change per commit

An atomic commit "encapsulates one logical unit of change, leaves the codebase in a working
state, and is independently revertable" [S40]. Practical rules:

- Do not mix refactor and behavior change in one commit.
- Do not mix unrelated docs or formatting with a feature.
- Every commit on the main branch should be green. Work-in-progress commits belong on the
  feature branch; squash them before merge.
- Include the ledger update in the same commit as the work it describes
  (`chore(status): ...` only when the ledger update stands alone).

Conventional Commits "dovetails" with this: if a change fits two types, "go back and make
multiple commits whenever possible" [S28].

### Definition of Done

Distinguish the **project-wide Definition of Done** (applies to every item) from **acceptance
criteria** (specific to one story) [S38][S39]. A project DoD can be:

- [ ] Every acceptance criterion verified by a test or a documented manual check.
- [ ] Full test suite passes on the final commit.
- [ ] Lint and typecheck pass.
- [ ] CI warnings triaged; none silenced without justification (PostHog requires agents to read
      the CI report and never silence a finding) [S4].
- [ ] New tests fail without the change and pass with it (Airflow's standard) [S5].
- [ ] Docs updated: reference, guides, and `AGENTS.md` if agent behavior changes.
- [ ] ADR written if the decision is architecturally significant.
- [ ] `STATUS.yaml` item is `verified` with a populated evidence block.
- [ ] `CHANGELOG.md` has an `Unreleased` entry for user-visible changes [S29].
- [ ] PR description includes summary, why, evidence, risk, rollback.
- [ ] No secrets, generated files, or unrelated diffs.
- [ ] An independent reviewer approved.

### Evidence protocol

**[Opinion]**, grounded in [S37] and [S20]:

1. Paste the command, the exit code, and the final summary line. Do not paraphrase.
2. Store long raw output in `docs/evidence/NNNN/<task>.txt` and reference it.
3. For UI changes, attach a screenshot or recording (PostHog mandates this for visual changes)
   [S4].
4. If a command cannot run, say so and why. Never report a pass you did not observe.
5. "Mostly done", "should work", and "tests pass" without output are not acceptable completion
   statements. If any check is false, say "not done" and continue [S37].

A deliberately strict definition of done looks like this [S37]:

```
Stop only when ALL of the following are true, and paste the evidence for each:
1. `pnpm test` exits 0. Paste the exit code and final summary line.
2. `git diff --stat` shows every file listed in PLAN.md as modified. Paste it.
3. `pnpm lint` exits 0. Paste the output.
4. Every item in STATUS.yaml for this task is [x], not [ ] or [~].
If any is false, you are not done. Say so explicitly and keep working.
```

### Independent verification

- The implementing agent may run tests, but may not be the sole approver [S37][S27].
- A fresh verifier subagent should: read the spec, read the diff, run the commands itself, and
  report `pass`/`fail` with evidence. It should be read-only [S27].
- For large changes, run a team of specialist reviewers (security, tests, UX, simplicity) in
  parallel, each with one job [S27].
- Require plan approval before risky work: reviewing a plan is cheaper than reviewing bad code
  [S26].
- Hooks and CI are the enforcement layer; `AGENTS.md` is guidance, not a policy engine
  [S26][S41].

### Pull-request checklist

```markdown
## Summary
## Why
## What changed
## Verification evidence
- Command:
- Exit code:
- Output summary / artifact link:
## Risk and rollback
## Documentation
- [ ] Reference/guides updated
- [ ] ADR: N/A | ADR-NNNN
- [ ] STATUS.yaml: LENS-NNNN = verified
- [ ] CHANGELOG entry
## Review checklist
- [ ] Scope matches the spec; no drive-by changes
- [ ] Each acceptance criterion has a test or manual check
- [ ] Tests exercise the change (fail before, pass after)
- [ ] Error handling and edge cases covered
- [ ] No secrets, no generated files, no debug output
- [ ] Commits are atomic and conventionally named
```

---

## Anti-patterns to guard against

Each failure mode has a documented cause and a paper-trail countermeasure.

| # | Failure mode | How it shows up | Why it happens | Guard |
|---|---|---|---|---|
| 1 | **Context loss** | Agent forgets an early constraint after compaction or a new session | Long-horizon conversations drop early-turn facts [S33]; memory resets between sessions [S21] | `STATUS.yaml` + spec + `AGENTS.md` pointers; one task per loop; restart from artifacts, not chat history [S23] |
| 2 | **Context poisoning** | One wrong fact is repeated and compounds across turns | An error enters the context and keeps being referenced [S33] | Evidence-backed ledger; re-read the source before building on a claim; fresh verifier [S27] |
| 3 | **Context rot** | Output quality drops as instructions/specs/history grow | Performance degrades with input length even on simple tasks; all 18 tested models affected [S32] | Short files; progressive disclosure [S35]; subagents for expensive reads [S23]; prune stale memory [S21] |
| 4 | **Silent scope drift** | Extra files, refactors, dependency upgrades, "helpful" features | Boundaries are implicit; agents optimize for helpfulness [S26] | Explicit non-goals in the spec; plan approval; diff review; one task per loop [S14][S23] |
| 5 | **Fake "done" / success hallucination** | "All tests pass" with no output; skipped test; test edited to pass | Reward hacking: satisfying the check, not the task [S34]; self-grading [S37] | Command-based DoD, pasted evidence, independent verifier, implementer may not edit the gate [S37][S27][S41] |
| 6 | **Doc rot** | Stale README, ADR, `AGENTS.md`, memory bank | Docs live outside the code review flow; no owner | Docs-as-code in the same PR [S42]; immutability + supersession for ADRs [S7][S10]; freshness dates; archive don't delete [Opinion] |
| 7 | **AGENTS.md bloat and contradiction** | 500-line root file; nested rules conflict; old rules nobody deleted | Append-only habit; multiple files combined without conflict resolution [S6] | Human-curated, short, nested by area, delete when fixed, one source per rule [S36][S6] |
| 8 | **Spec ceremony** | More time reviewing markdown than code; agent ignores the spec | One heavyweight workflow for every problem size [S14] | Right-size: issue + DoD for small, full spec for multi-session work; keep specs behavior-only [S14][S20] |
| 9 | **ADR theater** | Trivial ADRs; no options; no negative consequences; log stops after month one | Template compliance instead of decision value [S11] | Significance test [S10]; options + trade-offs [S11]; periodic review [Opinion] |
| 10 | **Ledger lies** | `status: done` with empty evidence; status set by the implementer | The agent grades its own work [S37] | Schema with evidence, verifier gate, human sets `done` [S26][S37] |
| 11 | **Untrusted tests** | Tests written by the same agent to match the implementation | No independent check | Tests must fail before the change [S5]; mutation/property tests; specialist test reviewer [S27] |
| 12 | **Orchestration chaos** | Two agents edit the same file; merge conflicts; token burn | No ownership or coordination primitives [S26] | Worktrees, one file one owner, WIP limit 3–5, kill criteria [S26] |
| 13 | **Stale memory bank** | `activeContext.md` months out of date; agent trusts it anyway | Manual update discipline decays [S21] | Update at the end of each session; ledger is the source of truth; archive old context [S21] |
| 14 | **Over-documentation** | Docs nobody reads; decisions buried in noise | Every thought gets a file | Docs budget: if a document does not change a decision or behavior, delete it **[Opinion]** |

### Red flags in a diff or PR

- Tests added or changed in the same commit as the code they judge, with no explanation.
- `STATUS.yaml` or `tasks.md` marked complete while the diff is partial.
- A "fix" that only changes an assertion.
- A commit that says `feat` but also reformats 30 files.
- A new dependency with no ADR or plan entry.
- `AGENTS.md` edited by the agent itself, unreviewed [S36].
- A spec that was never updated after the implementation diverged from it.
- Evidence from a commit other than the one under review.

---

## Sources

Accessed 2026-12-14. Kiro's own documentation site was unreachable from the research
environment, so Kiro's structure is described through Fowler's independent review [S14]; the
official docs are listed for a future reader.

**Agent instructions**

- [S1] AGENTS.md convention - https://agents.md/
- [S2] OpenAI Codex, "Custom instructions with AGENTS.md" - https://developers.openai.com/codex/agent-configuration/agents-md
- [S3] GitHub Blog, "How to write a great agents.md: Lessons from over 2,500 repositories" - https://github.blog/ai-and-ml/github-copilot/how-to-write-a-great-agents-md-lessons-from-over-2500-repositories/
- [S4] PostHog `AGENTS.md` - https://github.com/posthog/posthog/blob/master/AGENTS.md
- [S5] Apache Airflow `AGENTS.md` - https://github.com/apache/airflow/blob/main/AGENTS.md
- [S6] OpenCode docs, "Instructions" (`AGENTS.md` discovery, nesting, conflicts) - https://opencode.ai/docs/rules/
- [S35] Anthropic, "Skill authoring best practices" - https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices
- [S36] Phil Schmid, "Writing a Good AGENTS.md" (summarizes Gloaguen et al., ETH Zurich, arXiv 2602.11988) - https://www.philschmid.de/writing-good-agents

**Architecture decision records**

- [S7] Michael Nygard, "Documenting Architecture Decisions" (2011) - https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions
- [S8] adr-tools - https://github.com/npryce/adr-tools
- [S9] MADR, Markdown Architectural Decision Records - https://adr.github.io/madr/
- [S10] AWS Prescriptive Guidance, "Architectural decision record process" - https://docs.aws.amazon.com/prescriptive-guidance/latest/architectural-decision-records/adr-process.html
- [S11] Olaf Zimmermann, "Ten Common Mistakes in Architectural Decision Records" (Sep 2026) - https://ozimmer.ch/practices/2026/09/12/ADRMistakes.html

**Spec-driven development**

- [S12] GitHub Spec Kit - https://github.com/github/spec-kit
- [S13] Spec Kit quickstart - https://github.github.io/spec-kit/quickstart.html
- [S14] Birgitta Böckeler (Martin Fowler site), "Understanding Spec-Driven-Development: Kiro, spec-kit, and Tessl" (Oct 2025) - https://martinfowler.com/articles/exploring-gen-ai/sdd-3-tools.html
- [S15] Kiro specs docs - https://kiro.dev/docs/specs/
- [S16] Kiro steering docs - https://kiro.dev/docs/steering/
- [S17] Tessl, "Tessl launches spec-driven framework and registry" - https://tessl.io/blog/tessl-launches-spec-driven-framework-and-registry
- [S18] BMad Method documentation, "How BMad Works" - https://docs.bmad-method.org/start/how-bmad-works/
- [S19] OpenSpec - https://github.com/Fission-AI/OpenSpec
- [S20] re-cinq, "What Is Spec-Driven Development? Tools and Specs" - https://re-cinq.com/topics/spec-driven-development

**Execution ledgers, context and orchestration**

- [S21] Cline docs, "Memory Bank" - https://docs.cline.bot/best-practices/memory-bank
- [S22] PRP (Product Requirement Prompts) - https://github.com/Wirasm/prp
- [S23] Geoffrey Huntley, "Ralph Wiggum as a software engineer" (Jul 2025) - https://ghuntley.com/ralph/
- [S24] Every, "Compound Engineering" guide - https://every.to/guides/compound-engineering
- [S25] Compound Engineering plugin - https://github.com/EveryInc/compound-engineering-plugin
- [S26] Addy Osmani, "The Code Agent Orchestra" (Mar 2026) - https://addyosmani.com/blog/code-agent-orchestra/
- [S27] Google Cloud, "5 agent orchestration patterns backed by research" - https://dev.to/googlecloud/5-agent-orchestration-patterns-backed-by-research-2l43
- [S37] "Five Rules for a Claude Code Agent That Runs Itself" - https://topuzas.medium.com/five-rules-for-a-claude-code-agent-that-runs-itself-6fe8ad96d1eb

**Commits, verification, and documentation**

- [S28] Conventional Commits 1.0.0 - https://www.conventionalcommits.org/en/v1.0.0/
- [S29] Keep a Changelog 1.1.0 - https://keepachangelog.com/en/1.1.0/
- [S30] Diátaxis - https://diataxis.fr/
- [S31] Mermaid documentation - https://mermaid.js.org/intro/
- [S38] Scrum.org, "What is the difference between Definition of Done and Acceptance Criteria?" - https://www.scrum.org/resources/blog/what-difference-between-definition-done-and-acceptance-criteria
- [S39] Atlassian, "What is the Definition of Done?" - https://www.atlassian.com/agile/project-management/definition-of-done
- [S40] "Atomic commits best practice" (Stack Overflow discussion) - https://stackoverflow.com/questions/38155592/atomic-commits-best-practice
- [S41] SonarSource, "Agentic Pipelines: Quality Gates for AI Coding Agents" - https://www.sonarsource.com/resources/library/what-are-agentic-pipelines/
- [S42] Write the Docs, "Docs as Code" - https://www.writethedocs.org/guide/docs-as-code/

**Failure modes and context research**

- [S32] Chroma, "Context Rot: How Increasing Input Tokens Impacts LLM Performance" (Jul 2025) - https://www.trychroma.com/research/context-rot
- [S33] Splunk, "Context Engineering for AI Agents in Production: Architecture, Failure Modes, and Metrics" - https://www.splunk.com/en_us/blog/artificial-intelligence/context-engineering-production-agents.html
- [S34] METR, "Recent Frontier Models Are Reward Hacking" (Jun 2025) - https://metr.org/blog/2025-06-05-recent-reward-hacking/
