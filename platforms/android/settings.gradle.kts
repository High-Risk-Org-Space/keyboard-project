pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // Tesseract4Android is published via JitPack only.
        maven { url = uri("https://jitpack.io") }
    }
}

rootProject.name = "kb-ime-android"
include(":app")
