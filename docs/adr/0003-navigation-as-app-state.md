# ADR-0003: Shell navigation is typed application state, not URL routing

Status: accepted · 2026-12-14

## Context
Relay is a desktop app with a fixed set of top-level areas and per-workspace state that must
survive switching areas (open files, scroll positions, running streams).

## Decision
Top-level navigation is a typed `AreaId` held in a small store (`src/app/navigation.tsx`).
Area views stay mounted while hidden so in-progress state is preserved. A router can be added
inside an area later if deep linking (e.g. `relay://`) needs it.

## Consequences
- + No URL/route mismatch, no extra dependency, exhaustive type checking on areas.
- − Deep links will need a small mapping layer when they arrive.
