plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "com.sc6531emu"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.amorphn.sc6531emu"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"

        ndk {
            abiFilters += listOf("arm64-v8a")
            // Enable armeabi-v7a later with: ./build-android.sh --armv7
        }
    }

    buildTypes {
        create("perf") {
            initWith(getByName("release"))
            isDebuggable = false
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
        }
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
        compose = true
    }
    packaging {
        jniLibs {
            // Keep uncompressed & 16 KB page-aligned on Android 15+.
            useLegacyPackaging = false
        }
    }
}

// Optional Gradle task invoking cargo-ndk (pass -PskipRust=true if built via build-android.sh).
val skipRust = (project.findProperty("skipRust") as? String)?.toBoolean() ?: false
val buildRustArm64 by tasks.registering(Exec::class) {
    workingDir = file("${rootDir}/../android")
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "-o", "${projectDir}/src/main/jniLibs",
        "build", "--release"
    )
    isEnabled = !skipRust
}

tasks.matching { it.name == "preBuild" }.configureEach {
    if (!skipRust) {
        dependsOn(buildRustArm64)
    }
}

// Keep offline `assemblePerf` working when lint-gradle isn't cached locally.
tasks.matching {
    it.name.contains("Perf") && it.name.contains("lintVital", ignoreCase = true)
}.configureEach {
    enabled = false
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.core:core-ktx:1.15.0")
}
