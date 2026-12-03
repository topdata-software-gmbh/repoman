# Specification Quality Checklist: Repositories on Remote Machines

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-11-29
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Validation pass 1 (2026-11-29): all items satisfied after two wording fixes.
  FR-004 originally named the mechanism ("walk a machine's filesystem"); it now
  states the behaviour ("must not search for repositories again on start").
  FR-010 named an internal artefact ("index, or metadata"); it now states the
  user-observable promise ("nothing left behind that changes what Git reports").
- The transport, cadence mechanism and connection model deliberately stay out of
  this spec; they are decided in
  [ADR 261129-1](../../_ai/technical_decisions/ADR__261129-1__remote-machines-over-ssh-polling.md)
  and belong in the plan.
- FR-007/FR-009/SC-001 fix the freshness numbers (5 s, up to 15 s for new
  untracked files). They come from the measurement in the ADR and are the only
  numeric commitments the spec makes about time.
- FR-010 with SC-003 is the read-only guarantee carried over from the product's
  goals; it is deliberately phrased so it can be tested by comparing a machine's
  repository state before and after a review session.
- Scope boundary worth watching in the plan: this feature adds machines, not a
  hosted service. Machines are configuration, credentials stay with the user's
  existing access (FR-017).
