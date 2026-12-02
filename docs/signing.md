# Switching signing on

For whoever releases termwall. The policy people read is
[code-signing-policy.md](code-signing-policy.md). Checked against
[SignPath Foundation's terms](https://signpath.org/terms) and
[SignPath's documentation](https://docs.signpath.io/trusted-build-systems/github) on 2026-12-02.

Until the steps below are done a release is unsigned, as it always was. Nothing waits for them.

## Before applying

- Two-factor authentication on the GitHub account (the terms require it there and at SignPath).
- The README links the code signing policy, and so does each release's text from then on.
- Read the terms' limits: own code only, no proprietary parts beyond system libraries, every
  release approved by hand, and SignPath Foundation is named as the publisher, not PantoYT. They
  also look at the project's reputation and may say no.

Apply at <https://signpath.org/apply>.

## After the approval

At SignPath: a project with the slug `termwall`, the predefined trusted build system GitHub.com
linked to it, a signing policy `release-signing`, and these two artifact configurations.

`programs`:

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <parameters>
    <parameter name="version" required="true" />
  </parameters>
  <zip-file>
    <pe-file-set product-name="termwall" product-version="${version}">
      <include path="termwall.exe" />
      <include path="termwallw.exe" />
      <include path="uninstaller.exe" />
      <for-each>
        <authenticode-sign />
      </for-each>
    </pe-file-set>
  </zip-file>
</artifact-configuration>
```

`installer`:

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <parameters>
    <parameter name="version" required="true" />
  </parameters>
  <zip-file>
    <pe-file path="termwall-setup-*.exe" product-name="termwall" product-version="${version}">
      <authenticode-sign />
    </pe-file>
  </zip-file>
</artifact-configuration>
```

On GitHub, in the repository's settings under Secrets and variables > Actions:

| kind | name | value |
|---|---|---|
| variable | `SIGNPATH_ORGANIZATION_ID` | the organization's id at SignPath (this one switches signing on) |
| secret | `SIGNPATH_API_TOKEN` | the token of a SignPath user who may submit to the policy |
| variable, only if named otherwise | `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_POLICY_SLUG` | defaults: `termwall`, `release-signing` |

Then change the "Status" paragraph of the policy page.

## A signed release

Pushing the tag starts the build as before. It stops twice for an approval at SignPath: for the
programs with the uninstaller, then for the installer packed from them. It waits up to four hours
each time, and a release that can't be signed fails rather than going out unsigned. Deleting the
variable switches signing off again.

Why two: the programs have to be signed before they go into the installer, and Inno Setup only
takes a signed uninstaller between two runs of its compiler (`SignedUninstaller`).
`installer/build.ps1` does both halves (`-Step unsigned`, `-Step pack`). The job
`signing-rehearsal` of the workflow (a manual run of it) goes the same way with a certificate it
makes itself, and installs the result. What has never run is SignPath's own step.
