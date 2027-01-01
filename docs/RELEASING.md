# Releasing

Installed versions accept an update only if `SHA256SUMS.txt` is signed with the private half of
`assets/update.pub`. That key is the trust anchor for every user, so it lives in two places only: your backup
and the secret `UPDATE_KEY` of the GitHub environment `release`. Why: `decisions/0007-updates.md`.

## One-time setup

Do this in the repository settings on GitHub **before** running the script and before the first tag. A workflow
that names a missing environment creates it without any protection.

1. **Settings → Environments → New environment**, name `release`.
2. In it, **Deployment branches and tags → Selected branches and tags → Add deployment branch or tag rule**:
   ref type **Tag**, pattern `v*`. Keep this the only rule.
3. In it, enable **Required reviewers** and add yourself. Leave **Prevent self-review** off, or nobody can
   approve your releases. Disable **Allow administrators to bypass configured protection rules**.
4. **Settings → Rules → Rulesets → New ruleset → New tag ruleset**: enforcement **Active**, target pattern
   `v*`, enable **Restrict creations**, **Restrict updates** and **Restrict deletions**, and add only the
   **Repository admin** role to the bypass list. The workflow file that gets the key is the one in the tagged
   commit, so only you should be able to create such tags.
5. **Settings → Secrets and variables → Actions → Repository secrets**: there must be no `UPDATE_KEY`.
   A repository secret is readable by every workflow of every branch.

Then, on your own PC, with `gh auth login` done and a backup path outside of the repository:

```powershell
./scripts/update-key.ps1 -Backup D:\safe\gstream-update-key.pem
```

It checks the deployment rule, creates the key, stores the secret and writes `assets/update.pub`. Commit that
file. Move the backup into a password manager (as an attachment or a secure note with the whole text) and keep
a second copy offline. The file is not encrypted.

## Restoring from the backup

If the secret is lost, the environment was deleted or an upload failed: set up the environment as above, put
the backup into a file again and run the same command with its path. The script uploads that key and refuses
one that doesn't belong to `assets/update.pub`. It never deletes or overwrites the backup.

If both the secret and the backup are lost, or the key leaked, there is no way to tell installed versions about
a new one: publish a new key in a new release and ask users to run its installer once.

## A release

Set the version in `Cargo.toml` and the same in `android/version.properties` (a test fails otherwise), add its
section to `CHANGELOG.md`, merge into `main`, push the tag `vX.Y.Z`. The workflow builds without any secret, then waits for your approval (**Actions → the run → Review
deployments**) before signing and publishing.

Besides the versioned setup, a release carries it as `GStream-setup-x64.exe`: the README links to that name and
`install.ps1` downloads it.

The release build needs the secrets `PET_CATS_1` to `PET_CATS_5` with the cats' pictures ([PETS.md](PETS.md)) and stops
without them.

## Code signing (Authenticode)

Not done yet: it needs a certificate that only the publisher can get, with a check of their identity. Windows SmartScreen warns
until then. What is prepared:

- `./scripts/package.ps1 -Sign THUMBPRINT` signs `GStream.exe` and the installer with a certificate from the Windows
  certificate store, with a timestamp. `GSTREAM_SIGN_THUMBPRINT` does the same. Needs `signtool` from the Windows SDK.
- Without a thumbprint nothing changes. The Ed25519 signature of updates is independent of it and stays.

Since 2023 the keys of such certificates must be in hardware or a cloud service, so a file with a key in a GitHub secret isn't
possible. For GitHub's builds that means a cloud signer (for example Azure Trusted Signing, or SignPath for open source projects) in a job
of its own between `build` and `publish`, as `build` runs foreign code and must not reach a signing service. The checksums have to be
made after signing. Add that job once there is an account; it can't be tested before.

## Android

No APK is published yet. Signing it and keeping the key: [ANDROID.md](ANDROID.md#release-signing). For each
version, set `android/version.properties` and add `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`.
Its tag is `android-vX.Y.Z`, which `release.yml` (tags `v*`, Windows) leaves alone and which F-Droid builds from
by itself once the app is accepted there: [F-DROID.md](F-DROID.md).
