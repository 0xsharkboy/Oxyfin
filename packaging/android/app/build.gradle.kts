plugins {
    id("com.android.application")
}

val cargoToml = rootDir.resolve("../../Cargo.toml")
val release = providers.fileContents(layout.projectDirectory.file(cargoToml.path)).asText.map {
    Regex("""(?m)^version = "(.+)"$""").find(it)?.groupValues?.get(1)
        ?: error("no version in $cargoToml")
}

android {
    namespace = "io.github.x0xsharkboy.oxyfin"
    compileSdk = 37
    buildToolsVersion = "36.0.0"
    // The app has no Kotlin code, so its library stays out of the APK.
    enableKotlin = false

    defaultConfig {
        applicationId = "io.github.x0xsharkboy.oxyfin"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = release.get()
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
    }

    // build-native.sh already stripped the libraries.
    packaging.jniLibs.keepDebugSymbols += "**/*.so"
}
