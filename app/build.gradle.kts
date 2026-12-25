// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// The tests of the screens (ScreenTest) run the real screens with the real core on this computer, without a tablet.
// The core is built for it first:
//     cd rust-bridge && cargo build --profile ci --locked --features cli --lib
// Without the library these tests are skipped, except in CI, where they fail. -PhostCoreDir=... names another folder.
val hostCoreDir: File = rootProject.file(providers.gradleProperty("hostCoreDir").getOrElse("rust-bridge/target/ci"))

/** The Android that these tests run on: a jar that Gradle takes like every other dependency, not the tests on their way. */
val screenTestAndroid: Configuration by configurations.creating
val screenTestAndroidDir: Provider<Directory> = layout.buildDirectory.dir("screen-test-android")
val collectScreenTestAndroid by tasks.registering(Sync::class) {
    from(screenTestAndroid)
    into(screenTestAndroidDir)
}

/**
 * What git says about these sources; nothing without git or without the history (an archive of the sources, a shallow
 * copy). No time of the build and no word about changed files: one commit always gives the same app.
 */
fun git(vararg words: String): String = runCatching {
    providers.exec {
        workingDir = rootDir
        commandLine("git", *words)
        isIgnoreExitValue = true
    }.standardOutput.asText.get().trim()
}.getOrDefault("")

android {
    namespace = "com.sikkatu.sikkatucad"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.sikkatu.sikkatucad"
        minSdk = 24
        targetSdk = 34
        versionCode = 18
        versionName = "1.5.0"

        // which build this is, for the settings, the API and the passport of an edit (AppBuild)
        resValue("string", "build_git", git("describe", "--tags", "--long", "--match", "v[0-9]*", "--abbrev=7"))
        resValue("string", "build_date", git("show", "-s", "--format=%cs", "HEAD"))

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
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

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        viewBinding = true
    }

    testOptions {
        unitTests.isIncludeAndroidResources = true
        unitTests.all { test ->
            test.dependsOn(collectScreenTestAndroid)
            test.maxHeapSize = "2g"
            test.systemProperty("robolectric.offline", "true")
            test.systemProperty("robolectric.dependency.dir", screenTestAndroidDir.get().asFile.path)
            test.systemProperty("java.library.path", hostCoreDir.path) // for System.loadLibrary
            test.systemProperty("hostCoreDir", hostCoreDir.path) // for ScreenTest (Robolectric has its own java.library.path)
            test.jvmArgs("--add-opens=java.base/java.lang=ALL-UNNAMED", "--add-opens=java.base/java.io=ALL-UNNAMED")
        }
    }

    // F-Droid / reproducible builds: no Google-signed dependency-metadata blob in the APK or the bundle.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.core:core-splashscreen:1.0.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.activity:activity-ktx:1.9.1")
    implementation("androidx.constraintlayout:constraintlayout:2.1.4")
    implementation("androidx.documentfile:documentfile:1.0.1")

    // JVM unit tests of the 3D viewer's pure code (phase 4B). org.json: the copy inside android.jar only throws.
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")

    // The tests of the screens. Robolectric 4.14.1 wants its newest Android (15) whichever one the tests run on, so they
    // run on that one and nothing else is downloaded; the name of the jar is in its DefaultSdkProvider.
    testImplementation("org.robolectric:robolectric:4.14.1") {
        exclude(group = "org.robolectric", module = "nativeruntime-dist-compat") // 158 MB of Skia: nothing is painted here
    }
    screenTestAndroid("org.robolectric:android-all-instrumented:15-robolectric-12650502-i7")
}
