# Aether Desk — Build Handoff

Updated: 2026-12-11

## Current checkpoint

- Repository: https://github.com/kzen390-debug/aether-desk
- Base branch: `main`
- Base commit: `b1d24d40c036268eb413c89f2403c4a1a1b74a26`
- Work branch: `fix/tauri-frontend-hook-path`
- Hotfix commit: `59790d92f50defd5640b365ba8e755216092cafb` (initial config-only correction)
- This work is isolated from main and does not alter Gemini Neon's active branch/worktree.

## Verified failure on the base commit

GitHub Actions run: https://github.com/kzen390-debug/aether-desk/actions/runs/48808984999

Both Windows and Ubuntu jobs failed in the Tauri `beforeBuildCommand` step. The logs show npm looking for the frontend manifest outside the checkout:
- Windows: `D:\\a\\aether-desk\\frontend\\package.json`
- Linux: `/home/runner/work/aether-desk/frontend/package.json`

The workflow's Tauri projectPath is `apps/desktop`. The hook therefore resolves its relative npm prefix from that project root. `../../../frontend` escapes one directory above the repository; `../../frontend` resolves to the repository's frontend directory.

## Changes in this checkpoint

1. `apps/desktop/src-tauri/tauri.conf.json`
   - Changed `beforeDevCommand` to `npm --prefix ../../frontend run dev`.
   - Changed `beforeBuildCommand` to `npm --prefix ../../frontend run build`.
   - Kept `frontendDist` as `../../../frontend/dist`; it is a Tauri config-relative resource path and is not the working-directory-relative npm hook.

2. `.github/workflows/desktop-build-verification.yml`
   - Added a build-only Windows/Linux workflow for main pushes, pull requests to main, and the isolated hotfix branch.
   - It omits Tauri release/tag parameters, so it validates packaging without publishing a release.

## Verification status

- Base failure reproduced in both hosted runners: **PASS** (the same missing-manifest path error appears on both platforms).
- Corrected hook paths in committed config: **PASS** (static path calculation from `apps/desktop` reaches `<repo>/frontend`).
- Frontend production build after correction: **NOT TESTED** at the time this handoff was written.
- Windows Tauri bundle after correction: **NOT TESTED** at the time this handoff was written.
- Linux Tauri bundle after correction: **NOT TESTED** at the time this handoff was written.
- No local Cargo/npm test or build is claimed.

## Commands and CI procedure

The verification workflow performs:
1. `npm install` with working directory `frontend`.
2. Tauri build through `tauri-apps/tauri-action@v0` with `projectPath: apps/desktop`.

The Tauri hook under test is:
```sh
npm --prefix ../../frontend run build
```
It is invoked by Tauri from the desktop project root.

## Known remaining risks

- The Tauri security configuration still has `app.security.csp = null`; this hotfix intentionally does not change security policy.
- The app identifier `com.aetherdesk.app` produced a macOS bundle-identifier warning in the failed run.
- The current verification matrix covers Windows and Ubuntu Linux, not macOS.
- A successful build does not by itself prove browser automation, multi-agent cursor behavior, credential storage, or provider integrations work at runtime.

## Next task

Inspect the new `Desktop Build Verification` workflow on `fix/tauri-frontend-hook-path`. If either platform fails, identify the first genuine frontend/Rust/Tauri compiler error and fix it on this isolated branch. Do not merge to main until both platform jobs pass and the security-sensitive code has been reviewed.
