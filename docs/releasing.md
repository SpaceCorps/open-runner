# Releasing Open Runner

Use a clean checkout and a reviewed commit on main. The release workflow never has a publisher token
or access to a signing machine. CI builds are intermediate files. Distribute only the signed GitHub Release.

1. Match the version in Cargo.toml and Cargo.lock. Refresh third-party notices when dependencies change.
   Merge the pull request and check CI on the exact commit. Optional reviewed highlights in
   `docs/releases/vX.Y.Z.md` are included by the publisher before its generated notes.
2. Fetch main, review the commit and create a stable tag. For 0.2.0 the commands are
   `git tag -a v0.2.0 origin/main -m "Open Runner 0.2.0"` and `git push origin refs/tags/v0.2.0`.
3. Wait for [Release](https://github.com/SpaceCorps/open-runner/actions/workflows/release.yml).
   It checks the tag, runs CI and builds and smoke-tests the Windows and Linux clients.
   Hosted runners attest those archives and an export of the locked Mac source inputs.
4. On the Windows release PC, check out that tag. Use Python 3.11+, Git Bash, OpenSSH and an authenticated
   GitHub CLI with release permissions. Set `GIT_BASH` to the Bash executable and `WINDOWS_SIGN_SCRIPT`
   to the company's trusted Authenticode helper in Git Bash path syntax. It must support `--check`,
   in-place signing and `--verify-only`. Use the production Azure Artifact Signing profile.
5. Set `MAC_SIGN_HOST` to the verified SSH alias of the signing Mac. The logged-in desktop session
   must have the team's Developer ID Application identity, Xcode tools and a current stable Rust toolchain. Its private settings file
   `~/.spacecorps-asc/env` must specify `TEAM_ID` and either `NOTARY_PROFILE` or
   `ASC_KEY_PATH`, `ASC_KEY_ID` and `ASC_ISSUER_ID`. Keep keys on the Mac.
6. Run `python scripts/publish.py v0.2.0 RUN_ID` with the tag and numeric release workflow run ID.
   The script checks the workflow, commit and GitHub attestations before signing. It verifies
   the Windows publisher and timestamp. The Mac verifies the source digest, runs tests, builds the
   ARM64 client and checks its version, Developer ID signature and Apple notarization. The PC then creates
   the release with SHA256SUMS computed over the final files.
7. Download the five files into an empty directory and check `sha256sum -c SHA256SUMS`.
   Verify each Linux archive with `gh attestation verify FILE -R SpaceCorps/open-runner`.
   Windows and Mac archives change during signing. Verify their executables with
   `Get-AuthenticodeSignature` and `codesign --verify --strict` respectively.

For transient failures rerun the failed jobs. Fix source changes in a new patch version.
Keep published tags immutable.
