# Security

Please report vulnerabilities privately through **Security → Report a vulnerability** on
[GitHub](https://github.com/StrongeGurke/GStream/security/advisories/new), not in a public issue.

Only the newest release gets fixes. Releases are signed: `SHA256SUMS.txt.sig` is an Ed25519 signature of
`SHA256SUMS.txt` for the key in `assets/update.pub`. From 1.1.0 on, GitHub also attests which workflow built them:
`gh attestation verify GStream-setup-x64.exe --repo StrongeGurke/GStream`. Releases also carry an SBOM
(`GStream-<version>-sbom.spdx.json`) of the Rust packages in `Cargo.lock`; what else is shipped, such as libmpv, is in
`THIRD_PARTY.md`. None of this is a Windows publisher (Authenticode) signature.

## Known limits

- The files have no Windows code signature, so SmartScreen may warn. That needs a paid certificate.
- `install.ps1` compares checksums from the same release it downloads. It catches damaged downloads, not a taken-over
  account. The updater inside the app checks the Ed25519 signature.
- The assistant's program option runs what you name there with your rights. Only name programs you trust.
