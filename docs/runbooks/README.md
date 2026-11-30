# Operator runbooks

Day-to-day deployment, volumes, backup/restore, health checks, and TLS
termination are covered in [`../deployment.md`](../deployment.md).

Still required before v1.0:
- Database migration procedure (schema_migrations exists; document upgrade steps).
- Token provisioning/rotation/revocation drill.
- Storage pressure and quota response.
- Corrupt/missing blob incident.
- Server outage and cache client fallback.
- Upgrade/rollback procedure.
