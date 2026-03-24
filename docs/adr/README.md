# ADR

This directory stores Architecture Decision Records for OpenCompany.

## Purpose

Use ADRs to record important architectural decisions that affect boundaries, dependencies, abstractions, or long-term implementation direction.

`docs/Overview.md` explains the current system shape.

`docs/adr/*.md` explains why that shape exists and how major decisions were made over time.

## When to add an ADR

Add an ADR when a change:

- introduces a new architectural layer or crate
- changes dependency direction between modules
- adds a major abstraction such as agent, memory, workflow, or tool systems
- changes how apps interact with providers or agent runtimes
- affects long-term maintainability or extension strategy

## Naming

Use numbered files in ascending order:

- `0001-some-decision.md`
- `0002-another-decision.md`

Keep file names short and decision-oriented.

## Status values

Recommended status values:

- `Proposed`
- `Accepted`
- `Superseded`
- `Deprecated`

## Starting point

Use [0000-template.md](/Volumes/Data/work/src/github.com/xinjiyuan97/OpenCompany/docs/adr/0000-template.md) as the template for new records.
