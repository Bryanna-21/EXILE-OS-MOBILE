# System Service & IPC Contract (v0.1 Draft)

Status: Draft — Phase 0 (Bring-up & Prototyping Host)
Scope: Applies to all native userspace services and optional compatibility layers.

## 1. Least-Privilege Baseline
- No service runs as `root` unless explicitly justified and recorded in the Component Provenance Register.
- Services declare required capabilities, filesystem paths, and network access up front.
- Compatibility subsystems (Waydroid, Flatpak, Box64/Wine) must never hold unrestricted access to native user data or host devices.

## 2. IPC Transport & Isolation
- Native services communicate over explicit, typed endpoints (UNIX domain sockets with peer credential checks on Phase 0).
- Every endpoint enforces caller identity verification before processing requests.
- Android Binder (`/dev/binderfs/binder`) is strictly confined to the Waydroid compatibility subsystem.

## 3. Lifecycle & Failure Handling
- Each service defines clear `start`, `stop`, `health`, and `degraded` states.
- Native OS operation must remain functional when any optional compatibility subsystem is stopped, missing, or crashes.
- Services must emit structured logs without leaking secrets or user data.

## 4. Versioning
- Breaking interface changes require a new endpoint version (e.g. `v1` -> `v2`) rather than silent mutation.
