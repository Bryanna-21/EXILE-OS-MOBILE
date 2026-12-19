# Kernel-Readiness Gate

Status: CLOSED — Production kernel implementation is explicitly deferred.

## Mandatory Prerequisites Before Owner Approval
1. Process & thread lifecycle contracts documented.
2. Memory management and isolation contracts documented.
3. System call surface and IPC contracts frozen for v0.1.
4. Driver / HAL interface specifications validated against `xiaomi-sky`.
5. Scheduling, interrupt, and power management contracts defined.
6. Security enforcement model (zero-trust, least privilege) reviewed.
7. Native userspace services demonstrated independently on the Phase 0 host.

No custom kernel code may enter `main` until all seven items are signed off by the owner.
