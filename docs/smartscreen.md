# SmartScreen and signing Wakerd

Wakerd 0.1.0 ships as an unsigned `wakerd.exe` inside `wakerd-windows-x64.zip`. Windows then shows **"Windows protected your PC"** until the file or its publisher builds reputation. This note compares the current options, with prices checked on 2026-12-29. Nothing here was purchased or submitted.

## What SmartScreen actually checks

Microsoft documents two signals: publisher reputation (is the file signed, and by whom?) and file-hash reputation (has this exact binary been downloaded cleanly?). An unsigned file starts from zero on every new build. A signed file can carry publisher reputation across versions, but a new hash can still warn until reputation accumulates. There is no public threshold; Microsoft says it can take weeks and hundreds of clean installs.

Sources:

- [SmartScreen reputation for Windows app developers](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) (updated 2026-05-06)
- [Code signing options for Windows app developers](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) (updated 2026-11-10)

**EV certificates no longer give instant SmartScreen reputation.** Microsoft removed that behavior in 2024. OV and EV now build reputation the same way. Paying for EV only to skip SmartScreen is no longer justified.

The Microsoft Store is the only distribution path Microsoft describes as never showing SmartScreen download warnings, because the Store re-signs MSIX packages. Wakerd currently ships a zip of portable executables, not an MSIX Store package.

## Options compared

| Option | Cost (checked 2026-12-29) | Who in the EU can use it | SmartScreen |
|---|---|---|---|
| Stay unsigned, document "More info → Run anyway", keep GitHub attestation | Free | Anyone | Warning remains until hash reputation builds, and resets every release |
| Publish to winget (community repo) | Free | Anyone | Does **not** by itself grant SmartScreen reputation. See below |
| SignPath Foundation | Free for accepted OSS projects | OSS project, discretionary acceptance | Signed with SignPath Foundation as publisher; reputation still builds over time |
| Azure Artifact Signing (formerly Trusted Signing), Basic | [$9.99/month](https://azure.microsoft.com/en-us/pricing/details/artifact-signing/), 5,000 signatures; Premium $99.99/month | **Organizations** in the EU. **Individual developers only in the US and Canada** | Reputation builds over time; consistent identity helps later releases |
| OV certificate | About $150–300/year per Microsoft; SSL.com list price [$129/year](https://www.ssl.com/products/software-integrity/code-signing/ov/) plus key storage (YubiKey $379 or eSigner from $180/year) | Worldwide, usually a registered organization; some CAs issue to individuals | Same as Artifact Signing: warning until reputation accumulates |
| EV certificate | Microsoft: $400+/year. SSL.com list price [$349/year](https://www.ssl.com/products/software-integrity/code-signing/ev/) plus key storage | Organizations | **No instant bypass since 2024** |
| Microsoft Store (MSIX) | Free Store signing after a developer account | Worldwide | No SmartScreen download warning |

### Azure Artifact Signing / Trusted Signing

Microsoft's current guidance: Public Trust is available to organizations in the United States, Canada, the European Union, the United Kingdom, and several other listed countries. Individual developers must be in the United States or Canada.

- An individual maintainer living in the EU **cannot** enroll as an individual.
- An EU organization (company, or possibly a registered sole proprietorship) **can** apply through Organization identity validation. Microsoft has not published a dedicated confirmation for sole proprietorships; treat that as unverified until identity validation succeeds.
- A paid Azure subscription is required. Free and trial subscriptions are not supported.
- Artifact Signing does **not** give instant SmartScreen trust.

Sources: [quickstart](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart), [pricing](https://azure.microsoft.com/en-us/pricing/details/artifact-signing/), [code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options).

### OV and EV certificates

Since June 2023 the CA/Browser Forum requires the private key to live on an HSM or hardware token, so the certificate price is not the full first-year cost.

Checked list prices:

- SSL.com OV: [$129/year](https://www.ssl.com/products/software-integrity/code-signing/ov/); EV: [$349/year](https://www.ssl.com/products/software-integrity/code-signing/ev/); YubiKey +$379
- DigiCert OV: [from $696/year](https://www.digicert.com/signing/code-signing-certificates) ($44/month, 12-month subscription)
- Microsoft's summary range: OV $150–300/year, EV $400+/year ([code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options))

DigiCert also states that [EV-signed applications can still show SmartScreen warnings](https://knowledge.digicert.com/alerts/ev-signed-application-showing-microsoft-defender-smartscreen-warnings).

### SignPath Foundation

[SignPath Foundation](https://signpath.org/) provides free code signing for qualifying open-source projects. The certificate is issued to SignPath Foundation, which becomes the publisher name Windows shows.

Eligibility from [the Foundation terms](https://signpath.org/terms.html):

- OSI-approved license, no commercial dual-licensing, no proprietary components
- Actively maintained, already released, functionality documented
- No malware or PUA; hacking tools are out of scope
- Team uses MFA; authors, reviewers, and approvers are named
- A code-signing policy is published on the project home page
- Each release is built verifiably from the repository and manually approved for signing
- Acceptance is discretionary; SignPath requires verifiable reputation for downloadable apps

Wakerd is MIT-licensed, released as v0.1.0, and documented. It is a new repository with little public reputation, so acceptance is uncertain. Apply at [signpath.org](https://signpath.org/).

### winget

Publishing to [winget-pkgs](https://github.com/microsoft/winget-pkgs) is free. A draft manifest for the existing v0.1.0 zip is in [`packaging/winget/`](../packaging/winget/). Notes are in [`packaging/winget-draft.md`](../packaging/winget-draft.md). It has **not** been submitted.

Does `winget install` avoid SmartScreen?

- **Not reliably, and not in the same way as the Store.**
- For the default community `winget` source, WinGet can rewrite Mark of the Web after the downloaded installer matches the manifest SHA256. That can skip the "Open File - Security Warning" dialog. See [winget-cli#4176](https://github.com/microsoft/winget-cli/issues/4176) and [PR #625](https://github.com/microsoft/winget-cli/pull/625).
- SmartScreen reputation is a separate check on the executable. An unsigned `wakerd.exe` can still produce **"Windows protected your PC"** when launched, and Smart App Control on Windows 11 can block unsigned files that lack reputation.
- Portable zip packages have had cases where extracted files keep MotW. Users can `Unblock-File` if needed.
- WinGet itself does not currently show a separate unsigned-publisher prompt; those checks happen at validation and at Windows execute time ([winget-cli discussion #4327](https://github.com/microsoft/winget-cli/discussions/4327)).

So winget is worth doing for discovery and hash-checked installs. It is not a SmartScreen fix.

## Recommendation

1. **Now, free:** keep the GitHub attestation, document "More info → Run anyway", and keep the winget draft ready. Do not buy an EV certificate for SmartScreen.
2. **Best free signing if accepted:** apply to SignPath Foundation. That is the only no-cost Authenticode path that fits an individual OSS maintainer in the EU.
3. **If there is an EU organization and a paid Azure subscription:** Azure Artifact Signing Basic at $9.99/month is cheaper than a traditional OV certificate and fits CI. An individual in the EU cannot use the Individual identity path.
4. **If Artifact Signing and SignPath are both unavailable:** an OV certificate from a public CA, with HSM/token storage. Skip EV unless a driver or procurement rule requires it.

The release workflow can sign `wakerd.exe` and `wakerd-probe.exe` when `WINDOWS_SIGN_CERT_BASE64` and `WINDOWS_SIGN_CERT_PASSWORD` are set. If those secrets are absent, the step is skipped and the build stays unsigned.

## Verify the current unsigned build

```text
gh attestation verify wakerd-windows-x64.zip --repo GabinoTechOs/wakerd
```

v0.1.0 asset `wakerd-windows-x64.zip`:

- URL: https://github.com/GabinoTechOs/wakerd/releases/download/v0.1.0/wakerd-windows-x64.zip
- SHA256: `fbc65efcb8e0ef1df7a9c889240e1b679358133712a6ea70c8e1d64492564ddc`
- Size: 7,036,073 bytes
- Confirmed against the GitHub Releases API digest and a fresh download on 2026-12-29
