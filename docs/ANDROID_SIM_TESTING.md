# Android simulated-event testing

What it does: runs the Android IME through simulated user events on
GitHub-hosted VMs — Robolectric JVM tests for the service/views, then
UIAutomator instrumentation tests against the real native engine on
an API 34 x86_64 emulator — so typing, candidates, clipboard privacy,
sensitive-field suppression, drawer switching, rotation, and
random-input crash resistance are checked without a physical phone.

## Pieces

- `platforms/android/app/src/test/` — Robolectric tests
  (`KbInputMethodServiceTest`, `SensitiveFieldTest`,
  `ClipboardPrivacyTest`, `ui/CandidateBarViewTest`,
  `ui/QwertyKeyboardViewTest`) plus fakes in `fakes/`. The native
  engine does not exist on the JVM, so the service takes a test-only
  fake engine / InputConnection via internal hooks in
  `KbInputMethodService` (null in production).
- `platforms/android/app/src/androidTest/` — UIAutomator tests
  (`ImeLifecycleTest`, `TypingCandidateTest`, `DrawerSwitchingTest`,
  `RotationTest`, `PasswordFieldEmulatorTest`,
  `ClipboardPasteTest`, `MonkeyFuzzTest`) driving the real service +
  engine + starter dictionary in a test-only host activity. Each
  test enables/selects the IME via the shell `ime enable` /
  `ime set` commands, then resets the app to first-run state
  in-process (`resetForInstrumentationTest`). It must not use
  `pm clear` / `am force-stop` on the IME package: instrumentation
  runs inside the target app's process, so either command kills
  the test runner itself (signal 9 at the first test).
- Test-only x86_64 native library: `scripts/package-android.sh`
  packages extra ABIs only when `KB_ANDROID_ABIS` asks for them, and
  Gradle only includes x86_64 in the APK with `-PkbTestX86=true`.
  Default and release builds stay arm64-v8a only; the CI script
  asserts both directions on the built APKs.
- `scripts/ci/android-sim.sh [unit|emulator|all]` — CI entrypoint.
  The workflow owns checkout and toolchain setup; the script builds
  the starter dictionary (deterministic; tests assert starter
  entries such as ni→你), packages native libs + dictionary asset,
  runs the tests, and verifies the ABI gate.

## Workflow job spec (for the workflow owner)

Add one job to the existing `workflow_dispatch`-only workflow
(manual dispatch only, per AGENTS.md; no push triggers). It does
not need the full-dictionary job — the script builds the starter
dictionary itself.

```yaml
  android-sim:
    runs-on: ubuntu-latest
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-java@v4
        with:
          distribution: temurin
          java-version: '17'
      - name: Install Android SDK packages
        run: |
          SDKMANAGER="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
          yes | "$SDKMANAGER" --licenses > /dev/null || true
          "$SDKMANAGER" "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: aarch64-linux-android,x86_64-linux-android
      - uses: Swatinem/rust-cache@v2
      - uses: taiki-e/install-action@v2
        with:
          tool: cargo-ndk
      - uses: gradle/actions/setup-gradle@v4
      - name: Enable KVM for the emulator
        run: |
          echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' \
            | sudo tee /etc/udev/rules.d/99-kvm4all.rules
          sudo udevadm control --reload-rules
          sudo udevadm trigger --name-match=kvm
      - name: Robolectric/unit tests + ABI gate
        env:
          ANDROID_NDK_HOME: ${{ env.ANDROID_HOME }}/ndk/26.3.11579264
        run: scripts/ci/android-sim.sh unit
      - name: Emulator instrumentation tests
        uses: reactivecircus/android-emulator-runner@v2
        env:
          ANDROID_NDK_HOME: ${{ env.ANDROID_HOME }}/ndk/26.3.11579264
        with:
          api-level: 34
          target: google_apis
          arch: x86_64
          profile: pixel_6
          disable-animations: true
          emulator-options: -no-window -gpu swiftshader_indirect -noaudio -no-boot-anim -camera-back none
          script: scripts/ci/android-sim.sh emulator
      - name: Upload test reports
        if: always()
        uses: actions/upload-artifact@v4
        with:
          name: android-sim-test-reports
          path: |
            platforms/android/app/build/test-results/testDebugUnitTest/
            platforms/android/app/build/reports/tests/testDebugUnitTest/
            platforms/android/app/build/outputs/androidTest-results/
            platforms/android/app/build/reports/androidTests/
          if-no-files-found: ignore
          retention-days: 1
```

Notes:

- No signing secrets are needed: the debug test APK uses the
  ephemeral debug key unless `KB_KEYSTORE_*` env vars are set, and
  the release build in the ABI-gate check is only inspected, never
  shipped.
- `google_apis` (not `google_apis_playstore`) so shell `ime`
  commands behave like a plain AOSP image.
- The emulator phase re-runs dictionary/native packaging, so it
  also works if split into its own job later; in one job the cargo
  cache makes that a no-op.

## Running locally

```sh
# JVM tests only (Java 17 + Android SDK 34 required):
scripts/ci/android-sim.sh unit

# With a booted API 34 x86_64 emulator on adb:
scripts/ci/android-sim.sh all
```

## Privacy invariants under test

- Clipboard content is never recorded or previewed: tests set a
  marker clip and prove it appears in no view, no engine call, no
  app file, no preference, and no tap-type record — before or after
  an explicit Paste tap commits it to the editor.
- Sensitive fields (password variations, `IME_FLAG_NO_PERSONALIZED_LEARNING`,
  unknown `EditorInfo`) record nothing: no tap types, no engine
  composition/suggestions/predictions/stats, snippets hidden, no
  user-data save.
- Crash reporting carries tap types only; the fuzz tests assert the
  ring only ever contains the fixed type vocabulary.
