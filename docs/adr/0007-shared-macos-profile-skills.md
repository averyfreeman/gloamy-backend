# ADR-0007: Share reviewed macOS skills across domain profiles

## Status

Accepted

## Context

Gloamy exposes nine portable domain profiles built from reviewed Claude-Skills guidance. A separate Office Assistant profile duplicated the profile-selection flow and limited macOS computer-use skills to one profile. The macOS packages are maintained under `contrib/skills-macos` and include app-specific instructions that should only be offered when the corresponding app is installed and the package staged in the daemon workspace.

## Decision

Compose one shared macOS skill layer with every domain profile on macOS. Keep the nine domain catalogs and their kebab-case IDs stable. Pin the selected shared package set in the conversation revision, and validate the full package contents before loading them. Existing conversations keep their recorded scope. Office Assistant is removed from new profile listings and starts, while its legacy loader remains available to resume already-pinned threads.

## Consequences

- The profile preview reports all reviewed macOS packages and whether each is ready, missing, invalid, changed, or tied to an uninstalled app.
- New conversations receive only shared packages whose reviewed contents are staged and whose required app is installed. Generic Mac automation packages have no app prerequisite.
- Domain profile revisions created before this change continue to load without acquiring the new macOS scope.
- Existing Office Assistant threads can resume, but Office Assistant is no longer selectable.
- Display names omit symbols while API IDs remain stable kebab-case identifiers.
