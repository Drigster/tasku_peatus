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

// The cargo arguments each product flavor builds the Rust library with.
val rustFlavors = mapOf(
    "github" to emptyList(),
    // Without the self-update feature: no update checks.
    "noSelfUpdate" to listOf("--no-default-features"),
)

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
    // Where the app comes from decides whether it updates itself. See
    // rustFlavors above for what each one builds.
    flavorDimensions += "distribution"
    productFlavors {
        // Downloaded from GitHub releases: checks for and installs updates.
        create("github") {
            dimension = "distribution"
            isDefault = true
        }
        // Neither checks for nor installs updates.
        create("noSelfUpdate") {
            dimension = "distribution"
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

/** Builds the Rust library with cargo-ndk into [outputDir]. */
abstract class CargoNdkTask : Exec() {
    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty
}

// Every variant builds the Rust library with its flavor's cargo arguments, as
// a generated source of its native libraries, so its build runs the task first.
androidComponents {
    onVariants { variant ->
        val flavor = variant.flavorName ?: error("Variant ${variant.name} has no flavor")
        val cargoArgs = rustFlavors[flavor] ?: error("No cargo arguments for flavor $flavor")
        val task = tasks.register<CargoNdkTask>(
            "buildRustLibrary" + variant.name.replaceFirstChar(Char::uppercase)
        ) {
            workingDir("../..")
            // Cargo tracks changes to the Rust code itself, so always ask it.
            outputs.upToDateWhen { false }
            val androidHome = System.getenv("ANDROID_HOME") ?: System.getenv("ANDROID_SDK_ROOT") ?: ""
            environment("ANDROID_HOME", androidHome)
            environment("ANDROID_JAR", "$androidHome/platforms/android-36/android.jar")
            executable("cargo")
            // The output directory is only known once the variant wires it.
            argumentProviders.add(CommandLineArgumentProvider {
                listOf(
                    "ndk",
                    "-o", outputDir.get().asFile.path,
                    "-t", "arm64-v8a",
                    "--platform", "31",
                    "build", "--lib", "--release",
                ) + cargoArgs
            })
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoNdkTask::outputDir)
    }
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
