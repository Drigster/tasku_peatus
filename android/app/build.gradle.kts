plugins {
    alias(libs.plugins.android.application)
}

// The app's version is set once, in Cargo.toml.
val cargoVersion: String = rootProject.file("../Cargo.toml").readLines()
    .first { it.startsWith("version = ") }
    .substringAfter('"').substringBefore('"')

// 1.2.3 becomes 10203, so every release's code is higher than the last.
val cargoVersionCode: Int = cargoVersion.split('.')
    .map { it.toInt() }
    .let { (major, minor, patch) -> major * 10000 + minor * 100 + patch }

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
