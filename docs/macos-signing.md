# macOS signing and notarization

Current preview installers use an ad-hoc signature. Do not describe a preview as notarized. The optional signed build does not change a published release.

The GPUI signing script uses a temporary keychain, signs the application with hardened runtime, submits/staples the app, then signs and submits/staples the distributed DMG. Missing or rejected credentials fail closed; the actual signed path requires owner-provided credentials.

1. In your Apple Developer account, create a **Developer ID Application** certificate. Export it from Keychain Access as a password-protected `.p12` and Base64-encode the exported file.
2. In App Store Connect, use a **team** API key with Developer access for notarization. Copy its key ID and issuer ID and download the private `.p8` file.
3. In the repository's **Settings → Secrets and variables → Actions → Secrets**, add the six secrets below. Do not paste private keys or passwords into a chat, pull request, log, or commit.

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | Base64 of the exported `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | Export password |
| `APPLE_SIGNING_IDENTITY` | Full `Developer ID Application: …` identity from Keychain Access |
| `APPLE_API_KEY` | App Store Connect key ID |
| `APPLE_API_ISSUER` | App Store Connect issuer ID |
| `APPLE_API_KEY_P8` | Contents of the App Store Connect private key file |

4. On `main`, run **Package native Git Graph → Run workflow** with `notarize_macos` enabled. This exercises the Intel and Apple Silicon signing paths but does not publish a release.
5. Enable the repository Actions variable `MACOS_NOTARIZATION=true` only after both signed jobs pass. The next normal release tag then requires notarization; missing credentials, an Apple rejection, or a failed staple validation blocks publication instead of falling back to ad-hoc signing.

[Apple notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)
