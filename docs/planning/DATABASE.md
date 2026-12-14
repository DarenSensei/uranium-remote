# Initial Database Design — Uranium Remote

**Document ID:** UR-DB-001  
**Version:** 1.0 — Proposed

## 1. Design principles

- Store only data required for identity, device management, session coordination, and auditing.
- Never store passwords, private keys, refresh tokens, or session secrets in plaintext.
- Device IDs are identifiers, not credentials.
- Use UUIDs or another collision-resistant identifier for primary keys.
- Use UTC timestamps.
- Enforce authorization in application logic and, where appropriate, database constraints.
- Define retention and deletion policies before production.

## 2. Proposed tables

### users
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| email | VARCHAR | Unique login identifier, if email login is selected |
| password_hash | TEXT | Strong password hash only |
| status | VARCHAR | active, disabled, locked |
| created_at | TIMESTAMPTZ | UTC |
| updated_at | TIMESTAMPTZ | UTC |

### devices
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| owner_user_id | UUID | FK to users |
| device_id | VARCHAR | Public, non-secret device identifier |
| display_name | VARCHAR | User-editable name |
| platform | VARCHAR | Windows |
| os_version | VARCHAR | Reported OS version |
| public_key | TEXT | Device public key; private key stays protected locally |
| status | VARCHAR | pending, online, offline, revoked |
| last_seen_at | TIMESTAMPTZ | Nullable |
| created_at | TIMESTAMPTZ | UTC |

### device_pairings
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| device_id | UUID | FK to devices |
| paired_by_user_id | UUID | FK to users |
| pairing_method | VARCHAR | Explicitly approved method |
| permissions | JSONB | Narrowly scoped permissions |
| created_at | TIMESTAMPTZ | UTC |
| revoked_at | TIMESTAMPTZ | Nullable |

### sessions
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| controller_user_id | UUID | FK to users |
| host_device_id | UUID | FK to devices |
| access_mode | VARCHAR | attended or unattended |
| status | VARCHAR | requested, approved, rejected, connecting, active, ended, failed, revoked |
| started_at | TIMESTAMPTZ | Nullable |
| ended_at | TIMESTAMPTZ | Nullable |
| end_reason | VARCHAR | Nullable |
| created_at | TIMESTAMPTZ | UTC |

### session_permissions
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| session_id | UUID | FK to sessions |
| permission | VARCHAR | view_screen, control_input, transfer_file, clipboard |
| granted | BOOLEAN | Explicit grant |
| granted_at | TIMESTAMPTZ | Nullable |
| revoked_at | TIMESTAMPTZ | Nullable |

### refresh_tokens
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| user_id | UUID | FK to users |
| token_hash | TEXT | Store a hash, not the raw token |
| expires_at | TIMESTAMPTZ | Required |
| revoked_at | TIMESTAMPTZ | Nullable |
| created_at | TIMESTAMPTZ | UTC |

### audit_logs
| Column | Type | Notes |
|---|---|---|
| id | UUID | Primary key |
| actor_user_id | UUID | Nullable FK to users |
| device_id | UUID | Nullable FK to devices |
| session_id | UUID | Nullable FK to sessions |
| event_type | VARCHAR | Controlled event name |
| outcome | VARCHAR | success, denied, failure |
| metadata | JSONB | Exclude secrets and unnecessary personal data |
| created_at | TIMESTAMPTZ | UTC |

## 3. Important constraints and indexes

- Unique index on `devices.device_id`.
- Index `devices.owner_user_id`.
- Index `sessions.host_device_id`, `sessions.controller_user_id`, and `sessions.created_at`.
- Index `audit_logs.created_at`, `audit_logs.event_type`, and relevant foreign keys.
- Ensure revoked pairings cannot authorize new sessions.
- Ensure expired or revoked refresh tokens cannot be used.
- Use transactions for pairing, approval, and revocation state changes.

## 4. Open decisions

- Email/password versus passkey or another authentication method.
- Whether multiple owners can administer one device.
- Exact permission granularity and default permissions.
- Audit-log retention duration.
- Whether device presence is stored in PostgreSQL or maintained in a transient presence store.
- Whether local-only development uses PostgreSQL immediately or starts with a simpler test fixture.

This schema is a logical starting point. Validate normalization, constraints, migrations, and threat model before implementation.
