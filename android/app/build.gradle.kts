plugins {
    alias(libs.plugins.android.application)
}

// The app's version is set once, in Cargo.toml's [package] section.
val cargoVersion: String = run {
    val lines = rootProject.file("../Cargo.toml").readLines()
    val start = lines.indexOfFirst { it.trim() == "[package]" }
    check(start >= 0) { "Cargo.toml has no [package] section" }
    val versionLine = Regex("""^\s*version\s*=\s*"([^"]+)"""")
    lines.drop(start + 1)
        .takeWhile { !it.trim().startsWith("[") }
        .firstNotNullOfOrNull { versionLine.find(it)?.groupValues?.get(1) }
        ?: error("Cargo.toml's [package] section has no version = \"x.y.z\" line")
}

// 1.2.3 becomes 10203, so every release's code is higher than the last. That
// only holds for plain x.y.z versions with minor and patch under 100: 0.6.100
// would get 0.7.0's code, and a pre-release (0.7.0-rc.1) the code of its
// release, which then couldn't be installed over it.
val cargoVersionCode: Int = run {
    val parts = Regex("""^(\d+)\.(\d+)\.(\d+)$""").find(cargoVersion)?.destructured
        ?: error("Cargo version $cargoVersion isn't x.y.z, so it has no versionCode")
    val (major, minor, patch) = parts.toList().map { it.toInt() }
    check(minor < 100 && patch < 100) {
        "Cargo version $cargoVersion: minor and patch must be under 100 for the versionCode"
    }
    major * 10000 + minor * 100 + patch
}

android {
    namespace = "dev.drigster.taskupeatus"
    compileSdk {
        version = release(36) {
        }
    }

    defaultConfig {
        applicationId = "dev.drigster.taskupeatus"
        minSdk = 31
        targetSdk = 36
        versionCode = cargoVersionCode
        versionName = cargoVersion

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"

        // Phones only. Emulators would need x86_64, which roughly doubles
        // the APK size. Also keeps a stale x86_64 library in jniLibs/ out.
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    buildTypes {
        release {
            // R8 drops the unused parts of the Kotlin and AndroidX libraries.
            // proguard-rules.pro keeps the app's own classes, which the Rust
            // side calls through JNI by name.
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.getByName("debug")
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
    buildFeatures {
        viewBinding = true
    }
}

tasks.register<Exec>("buildRustLibrary") {
    workingDir("../..")
    val androidHome = System.getenv("ANDROID_HOME") ?: System.getenv("ANDROID_SDK_ROOT") ?: ""
    environment("ANDROID_HOME", androidHome)
    environment("ANDROID_JAR", "$androidHome/platforms/android-36/android.jar")
    commandLine("cargo", "ndk",
        "-o", "android/app/src/main/jniLibs/",
        "-t", "arm64-v8a",
        "--platform", "31",
        "build", "--lib", "--release")
}

tasks.named("preBuild") {
    dependsOn("buildRustLibrary")
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.appcompat)
    implementation(libs.material)
    implementation(libs.androidx.constraintlayout)
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.androidx.espresso.core)
    implementation(libs.androidx.startup.runtime)
}
