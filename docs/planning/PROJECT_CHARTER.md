# Project Charter — Uranium Remote

**Document ID:** UR-CHARTER-001  
**Version:** 1.0 — Draft  
**Status:** Awaiting Product Owner review  
**Date:** December 2026

## 1. Project overview

Uranium Remote is a proposed private Windows remote desktop and technical-support application. It is intended to let an authorized operator view and control a remote Windows computer with clear user consent and appropriate security controls.

## 2. Problem statement

Personal computer administration and customer troubleshooting can require physical access or repeated trips. A secure remote-support tool can make authorized diagnostics and maintenance more efficient while preserving customer awareness, consent, and control.

## 3. Objectives

- Deliver a maintainable Windows 10/11 desktop application.
- Support authorized remote viewing and control over LAN and Internet.
- Provide visible attended-session approval.
- Provide owner-configured, revocable unattended access in a later phase.
- Maintain device, session, and security audit records.
- Design toward 10+ concurrent sessions and validate through load testing.
- Begin development locally using free tools and defer cloud spending.

## 4. Scope

### In scope
- Windows desktop controller and host experience.
- Device identity, registration, and pairing.
- Attended remote sessions.
- Remote screen viewing and authorized input.
- LAN and Internet connection workflows.
- Session status and history.
- Secure device revocation.
- Later: unattended access, file transfer, clipboard, multi-monitor, cloud deployment.

### Out of scope for initial release
- macOS, Linux, Android, and iOS.
- Public account registration.
- Billing and subscriptions.
- Remote BIOS, pre-login, and secure-desktop access.
- UAC secure desktop interaction.
- Hidden access, covert monitoring, or bypassing security controls.

## 5. Stakeholders and responsibilities

| Stakeholder | Responsibility |
|---|---|
| Product Owner | Final authority on scope, priorities, approvals, and acceptance |
| Claude / engineering assistant | Analysis, recommendations, implementation support after approval, tests, and documentation |
| Technician/operator | Uses the application only with appropriate authorization |
| Host/customer | Controls whether an attended session is approved and can end the session |

## 6. Constraints and assumptions

- Windows 10/11 is the only initial target.
- Initial development budget is ₱0.
- Development and testing begin locally.
- Internet remote access in production will likely require a reachable signaling service and may require TURN relay infrastructure.
- Free local development does not guarantee free production operation.
- 10+ concurrent sessions is a capacity goal, not a current capability claim.
- Proposed technology choices remain subject to validation.

## 7. Success criteria

The project is successful when the Product Owner accepts a tested release that:
- Runs on supported Windows versions.
- Provides secure device pairing and authorized sessions.
- Clearly indicates when remote access is active.
- Supports the agreed LAN and Internet scenarios.
- Enforces authentication, authorization, and revocation.
- Has documented installation, operation, troubleshooting, and security behavior.
- Passes agreed functional, security, compatibility, and performance tests.

## 8. Governance and approval gates

No implementation begins until the Product Owner explicitly approves:
1. Requirements baseline.
2. Architecture and technology stack.
3. Sprint 1 scope and acceptance criteria.
4. Authorization to begin Sprint 1.

Any material change to scope, architecture, cost, or security posture must be presented for approval.

## 9. Initial delivery approach

Use iterative development with short sprints, demonstrable outcomes, documented acceptance criteria, and regular Product Owner review. Sprint dates and estimates are planning estimates, not commitments.
