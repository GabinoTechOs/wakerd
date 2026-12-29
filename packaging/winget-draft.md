# winget manifest draft (not submitted)

These files describe the existing **v0.1.0** GitHub release. They are a local draft only. Do not treat this folder as a published winget package.

Installer:

- URL: `https://github.com/GabinoTechOs/wakerd/releases/download/v0.1.0/wakerd-windows-x64.zip`
- SHA256: `fbc65efcb8e0ef1df7a9c889240e1b679358133712a6ea70c8e1d64492564ddc`

The zip is a portable layout (`wakerd.exe`, `wakerd-probe.exe`). The draft uses `InstallerType: zip` and `NestedInstallerType: portable`.

Validate locally, without submitting:

```text
winget validate --manifest packaging/winget
```

Submitting to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) is a separate, manual step and is out of scope for this draft.
