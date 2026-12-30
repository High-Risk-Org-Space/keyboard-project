# Keyboard Project Agent Guidelines

If a parent folder contains an `AGENTS.md`, read it first: it holds workspace-wide policy that also applies to this repo.

## Key Project Rules
1. **Privacy**: This repository is public (user decision 2026-12-13, to use free GitHub Actions minutes). Never commit secrets, credentials, personal data, or user learning/stats data; assume everything in git history is world-readable forever.
2. **Input privacy**: As an IME, this project handles everything a user types. Never add telemetry, cloud sync, or network calls for typed content without explicit user approval; default to fully on-device processing.
3. **Deployments / CI**: GitHub Actions builds run on the public repo's free minutes (user decision 2026-12-13). Workflows stay `workflow_dispatch` only — no automated CI on push — and only run with explicit user consent.
4. **Targets**: Linux x64, Windows x64, macOS ARM64, Android arm64-v8a only.
5. **Assets & dictionaries**: Track all external assets, word lists, corpora, and dictionary data (with their licenses) in `ASSETS_ATTRIBUTION.md`.
6. **Branches**: Work on feature branches off `dev`; `main` is for key milestones only.
