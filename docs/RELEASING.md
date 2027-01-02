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

Set the version in `Cargo.toml` (Android has its own, see below), add its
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

Android releases are their own: own version (`android/version.properties`), tag `android-vX.Y.Z`, which
`release.yml` (tags `v*`, Windows) leaves alone, own key and own GitHub release. The Windows updater only looks
at releases tagged `v*` that are not pre-releases, so it never sees them. While Android is early access, every
release of it is a GitHub **pre-release** and never "latest".

1. Set `versionName` and `versionCode` (`major * 10000 + minor * 100 + patch`, only ever upwards; Gradle and a
   test compare them). Add `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`, the section in
   `CHANGELOG.md` and the notes in `docs/releases/android-X.Y.Z.md`. Commit and push.
2. Wait for the workflow **Android** on that commit to pass (build, checks, emulator test). It runs for the
   branches it names.
3. On your PC, with a clean tree: `scripts/release-android.sh` ([ANDROID.md](ANDROID.md#release-signing)).
4. Install the `x86_64` APK in an emulator, and over the APK of the previous release: the sign-in stays.
5. Tag the commit the script names and publish its files:

   ```sh
   git tag -a android-vX.Y.Z -m "GStream Android X.Y.Z (early access)" <commit> && git push origin android-vX.Y.Z
   gh release create android-vX.Y.Z --prerelease --latest=false --verify-tag \
     --title "GStream Android X.Y.Z – EARLY ACCESS" --notes-file docs/releases/android-X.Y.Z.md \
     dist/android/*.apk dist/android/SHA256SUMS-android.txt
   ```

A published release is never overwritten: a fix is the next version. A different signing certificate is never
an update (see ANDROID.md). F-Droid builds from the tag once the app is accepted there: [F-DROID.md](F-DROID.md).
