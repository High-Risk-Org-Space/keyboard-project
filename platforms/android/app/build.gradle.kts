import java.io.File
import java.net.URI
import java.security.MessageDigest

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Test-only x86_64 native library for the API 34 x86_64 emulator job
// (scripts/ci/android-sim.sh). Off by default: release/debug APKs stay
// arm64-v8a only per AGENTS.md. Enable explicitly with -PkbTestX86=true;
// scripts/package-android.sh must also have packaged the x86_64 .so
// (KB_ANDROID_ABIS="arm64-v8a x86_64").
val kbTestX86: Boolean =
    providers.gradleProperty("kbTestX86").map { it.toBoolean() }.getOrElse(false)

android {
    namespace = "com.kbime.android"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.kbime.android"
        minSdk = 26
        targetSdk = 34
        // CI sets KB_VERSION_CODE=1000+run_number (monotonic; shipped
        // pre.1-pre.5 were all versionCode 1). Local builds default to 1.
        versionCode = System.getenv("KB_VERSION_CODE")?.toIntOrNull() ?: 1
        // Bump per release so versionName matches the release tag.
        versionName = System.getenv("KB_VERSION_NAME") ?: "0.1.0-pre.8"

        ndk {
            // Strictly arm64-v8a only per AGENTS.md (no 32-bit ABIs).
            // x86_64 is added only for emulator instrumentation runs
            // behind -PkbTestX86=true (see top of file); it is never
            // part of a default/release build.
            abiFilters.clear()
            abiFilters += "arm64-v8a"
            if (kbTestX86) {
                abiFilters += "x86_64"
            }
        }

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    // Persistent signing key, injected by CI from Actions secrets
    // (KB_KEYSTORE_PATH etc.). Without it, local builds fall back to the
    // ephemeral debug key and cannot update CI-signed installs in place.
    // See docs/DEVELOPMENT.md "Android signing".
    signingConfigs {
        create("persistent") {
            val ksPath = System.getenv("KB_KEYSTORE_PATH")
            if (!ksPath.isNullOrBlank()) {
                storeFile = file(ksPath)
                storePassword = System.getenv("KB_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KB_KEY_ALIAS")
                keyPassword = System.getenv("KB_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        getByName("debug") {
            if (!System.getenv("KB_KEYSTORE_PATH").isNullOrBlank()) {
                signingConfig = signingConfigs.getByName("persistent")
            }
        }
        release {
            if (!System.getenv("KB_KEYSTORE_PATH").isNullOrBlank()) {
                signingConfig = signingConfigs.getByName("persistent")
            }
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
        // Robolectric JVM tests (src/test) load real resources/layouts.
        unitTests.isIncludeAndroidResources = true
        unitTests.all {
            // Robolectric + android-all is heap-hungry; keep the fork
            // count at 1 so CI runners do not OOM with parallel forks.
            it.maxHeapSize = "1536m"
            it.maxParallelForks = 1
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    // On-device OCR (spec §8, decision 2026-12-30): Tesseract via
    // Tesseract4Android (Apache-2.0, Tesseract 5.5.1 + Leptonica
    // BSD-2). No telemetry, no cloud. Traineddata fetched pinned
    // below; see ASSETS_ATTRIBUTION.md.
    implementation("cz.adaptech.tesseract4android:tesseract4android:4.9.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
    // Robolectric simulated-event tests for the IME service/views.
    testImplementation("org.robolectric:robolectric:4.14.1")
    testImplementation("androidx.test:core:1.6.1")
    // Instrumentation (UIAutomator) tests on the x86_64 emulator.
    androidTestImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test:core:1.6.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

// --- Tesseract traineddata (pinned, hash-verified) ---------------------------
// eng + chi_sim from tesseract-ocr/tessdata_fast (Apache-2.0), pinned to an
// exact commit with SHA-256, same pattern as scripts/dict-inputs.tsv.
// Downloaded into generated assets as tessdata/<lang>.traineddata; the OCR
// activity copies them to app-private storage on first use.
val tessdataCommit = "87416418657359cb625c412a48b6e1d6d41c29bd"
val tessdataFiles = mapOf(
    "eng" to "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
    "chi_sim" to "a5fcb6f0db1e1d6d8522f39db4e848f05984669172e584e8d76b6b3141e1f730"
)
val tessdataOutDir = layout.buildDirectory.dir("generated/tessdata-assets")
val downloadTessdata by tasks.registering {
    outputs.dir(tessdataOutDir)
    doLast {
        val dir = tessdataOutDir.get().asFile.resolve("tessdata")
        dir.mkdirs()
        for ((lang, expectedSha) in tessdataFiles) {
            val dest = dir.resolve("$lang.traineddata")
            fun sha256(file: File): String =
                MessageDigest.getInstance("SHA-256")
                    .digest(file.readBytes())
                    .joinToString("") { "%02x".format(it) }
            if (dest.isFile && sha256(dest) == expectedSha) continue
            val url = URI(
                "https://raw.githubusercontent.com/tesseract-ocr/" +
                    "tessdata_fast/$tessdataCommit/$lang.traineddata"
            ).toURL()
            url.openStream().use { input ->
                dest.outputStream().use { input.copyTo(it) }
            }
            check(sha256(dest) == expectedSha) {
                "tessdata $lang SHA-256 mismatch (pinned $tessdataCommit)"
            }
        }
    }
}
android.sourceSets.getByName("main").assets.srcDirs(
    "src/main/assets", tessdataOutDir
)
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("Assets") }
    .configureEach { dependsOn(downloadTessdata) }
// Lint model tasks also read the generated assets dir as an input.
tasks.matching { it.name.lowercase().contains("lint") }
    .configureEach { dependsOn(downloadTessdata) }
