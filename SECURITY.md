# Security policy

CrateJet is pre-alpha. Do not expose it to the public internet or store sensitive build artifacts until authentication, TLS, tenant isolation, request limits, and security tests are implemented.

## Reporting a vulnerability

Do not open a public issue containing exploitable details or secrets. Use the repository host's private vulnerability reporting feature once enabled, or contact the maintainers through the security contact configured by the project owner.

## Supported versions

No stable release has been made. Security fixes are applied to the active development branch until a release support policy is established.

## Security requirements

See [`docs/security-model.md`](docs/security-model.md). Never commit credentials, private cache artifacts, or production data.
