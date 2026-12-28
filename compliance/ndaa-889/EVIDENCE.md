# NDAA Section 889 Supply-Chain Review - Evidence

> Supporting evidence for a Section 889 compliance attestation. This records that
> an automated covered-entity review was performed over the SBOMs below.

**Result: PASS**

| Field | Value |
|-------|-------|
| Standard | NDAA FY2019 Section 889 (covered-entity components) |
| Generated (UTC) | 2026-12-28T16:58:07Z |
| Repository | `scanopy/scanopy` |
| Assessed commit | `8dace9b7ae76a525a37597a0d8c04430be08f4f7` (8dace9b-dirty) |
| Components assessed | 9989 |
| Prohibited-entity hits | 0 |
| Reviewed exceptions | 1 |
| SBOM generator | syft 1.45.1 |
| Matcher | `tools/889/check-889.sh` @ 8dace9b |
| Vendor list | `tools/889/889-vendors.txt` @ 8dace9b (sha256 `b83a1d5c7a298f522c600973a9d6ff574b9ba991f967d0092852a70db79b5a16`) |

## Scope assessed

- Source tree at commit `8dace9b7ae76a525a37597a0d8c04430be08f4f7`
- Image: `server` (`latest`)
- Image: `daemon` (`latest`)

## Statement

The CycloneDX SBOM(s) listed below were generated with syft and assessed
with `tools/889/check-889.sh` against the committed Section 889 covered-entity
vendor list. **No component originating with a covered entity (Huawei, ZTE,
Hytera, Hikvision, Dahua) or a known subsidiary/affiliate was found.**

1 reviewed exception(s) were suppressed as documented
false positives (see [889-allow.txt](889-allow.txt) and [summary.txt](summary.txt)).

## Files in this bundle

- [evidence.json](evidence.json) - machine-readable evidence record
- [summary.txt](summary.txt) - matcher human summary (counts + exceptions)
- [sbom-source.cdx.json](sbom-source.cdx.json) - CycloneDX SBOM
- [sbom-server.cdx.json](sbom-server.cdx.json) - CycloneDX SBOM
- [sbom-daemon.cdx.json](sbom-daemon.cdx.json) - CycloneDX SBOM
- [889-vendors.txt](889-vendors.txt), [889-allow.txt](889-allow.txt) - the exact policy used
- [SHA256SUMS](SHA256SUMS) - digests of every file above
