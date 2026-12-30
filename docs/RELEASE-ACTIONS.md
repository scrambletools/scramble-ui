# Release actions

Shared steps for the apps' release workflows, under `.github/actions/`.
Each app keeps its own trigger, runner and packaging script, and uses
these for what is the same everywhere:

| Action | What it does | Runs on |
|---|---|---|
| `approve` | Lets a release through only with an unused code from an authenticator app | Any with Python |
| `sign-windows` | Signs files with Azure Artifact Signing and checks them | Windows |
| `winget` | Opens the winget pull request for a version | Windows |
| `microsoft-store` | Points the Store listing at a release's MSIs and submits it | Any of GitHub's runners |
| `microsoft-store-msix` | Sends a release's MSIX packages and holds them for Publish now | Any of GitHub's runners |
| `apple-keychain` | Puts the Apple certificates in a keychain for the run | macOS |
| `mac-app-store` | Validates, uploads and prepares an App Store package, and submits it in a later job | macOS |
| `aur` | Builds an AUR recipe on a clean Arch system, and sends it in a later job | Linux with Docker to prepare, any Linux to submit |

`microsoft-store` updates MSI and EXE listings only. Microsoft takes no
payment for those, so an app sold in the Store goes in as MSIX.

`microsoft-store-msix` states the price in every update, because an update
without one makes the app free. For an app priced by market in Partner
Center the API does not say the tier, so the step stops until its input
`price` names it, and that then becomes the one base price. It has been
run only against a stand-in for the Store.

An app names them at a commit, as it does scramble-ui itself. The jobs
sign in the app's environment `release`, which holds or can read the
secrets and which Azure trusts.

## Setting up

- **Sign-in:** the Azure and Microsoft Store steps need
  `permissions: id-token: write`. The Store's Entra application needs the
  role Manager in Partner Center.
- **First version:** each app's first winget, Microsoft Store and App Store
  version is submitted by hand, with its price. The steps update it.
- **Runners:** `apple-keychain` leaves the keychain on a Mac that is kept
  between jobs. Run it again there with `remove: true` under `if: always()`.
- **Release files:** they must be public before winget or an MSI listing is
  sent, and the publish job follows the one that drafts the release.

## What they send

By default the store steps send nothing: `submit` is false, and `release`
is `MANUAL`, which holds a version in the store. winget and an MSI listing
in the Microsoft Store have no such hold, so set `submit` only in a job
that is approved first.

`mac-app-store` takes two jobs. `until: prepare` uploads the package and
fills in the version in App Store Connect. `until: submit`, in a job that
is approved first, sends that version to App Review as it stands there.

`aur` also takes two jobs, as the AUR has no hold either. `until: prepare`
runs in the app's own build. It builds the recipe, checks every
processor's files against their checksums and writes `.SRCINFO`. The build
keeps that folder as its artifact `aur`, uploaded with
`include-hidden-files: true`. `until: submit`, in the approved job, checks
that the files at their public addresses still match, then sends the
folder. The recipe needs a sha256 checksum for every file, never `SKIP`.

## Approving a release

`approve` goes in a workflow that is started by hand and does all the
publishing. It takes a build's run number and the six digits an
authenticator app shows, and refuses unless

- the workflow runs from the default branch
- the build is a successful run of the named workflow on the named branch
- the code was current when the run was started, or up to two minutes before
- the code was not used before; each one leaves a tag, `approval/NUMBER`
- fewer than five runs of the workflow failed in the last hour

Whoever can change that workflow can take the check out or read its key.
So keep the workflow, the key and the store sign-ins in a repository that
only the approver can write to, rather than beside each app's code.

```yaml
on:
  workflow_dispatch:
    inputs:
      run: { description: The build's run number, required: true }
      code: { description: The code from the authenticator app, required: true }
concurrency: publish
jobs:
  approval:
    runs-on: ubuntu-24.04
    permissions: { actions: read, contents: write }
    outputs:
      commit: ${{ steps.approve.outputs.commit }}
    steps:
      - id: approve
        uses: scrambletools/scramble-ui/.github/actions/approve@COMMIT
        with:
          key: ${{ secrets.RELEASE_APPROVAL_KEY }}
          build-run: ${{ inputs.run }}
          build-repository: OWNER/APP
          build-workflow: release.yml
          build-branch: v1.2.3
```

Every publishing job has `needs: approval` and no `always()`, `failure()`
or `cancelled()` in its `if`. It takes the files of the approved run and
builds nothing. "Re-run failed jobs" repeats a failed store for that same
build without a new code.

## Using them

```yaml
  publish:
    needs: release
    if: github.ref_type == 'tag'
    runs-on: windows-latest
    environment: publish
    permissions: { contents: write, id-token: write }
    steps:
      - name: Publish the release
        shell: bash
        run: gh release edit "$GITHUB_REF_NAME" --repo "$GITHUB_REPOSITORY" --draft=false --latest
        env:
          GH_TOKEN: ${{ github.token }}
      - id: files
        shell: bash
        run: |
          version=${GITHUB_REF_NAME#v}
          at=https://github.com/$GITHUB_REPOSITORY/releases/download/$GITHUB_REF_NAME
          {
            echo "version=$version"
            echo "urls<<END"
            echo "$at/prev-$version-x64.msi|x64"
            echo "$at/prev-$version-arm64.msi|arm64"
            echo "END"
          } >>"$GITHUB_OUTPUT"
      - uses: scrambletools/scramble-ui/.github/actions/winget@COMMIT
        with:
          package: ScrambleTools.prev
          version: ${{ steps.files.outputs.version }}
          urls: ${{ steps.files.outputs.urls }}
          submit: true
          token: ${{ secrets.WINGET_TOKEN }}
      - if: ${{ !cancelled() && steps.files.outcome == 'success' }}
        uses: scrambletools/scramble-ui/.github/actions/microsoft-store@COMMIT
        with:
          product: ${{ vars.MSSTORE_PRODUCT_ID }}
          seller: ${{ vars.MSSTORE_SELLER_ID }}
          urls: ${{ steps.files.outputs.urls }}
          submit: true
          client-id: ${{ vars.MSSTORE_CLIENT_ID }}
          tenant-id: ${{ vars.AZURE_TENANT_ID }}
```

A release published with the workflow's own token starts no other
workflow, so whatever listens for `release: published`, such as the
site's, is started from this job or called from this run.

An app that publishes to its own site calls the same steps after the
files are up, with their addresses there. An address must name the
version, and its file must never change: both stores check or fetch it
again later.
