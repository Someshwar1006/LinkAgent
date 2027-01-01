import java.util.Properties

plugins {
    id("com.android.application") version "9.5.3"
    // The same version as the Kotlin inside the Android plugin.
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

// Made by tools/build-app.sh on first use, never committed.
val signing = Properties().apply {
    val f = rootProject.file("../keys/android.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

android {
    namespace = "app.linkagent"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    defaultConfig {
        applicationId = "app.linkagent"
        minSdk = 30
        targetSdk = 36
        versionCode = 54
        versionName = "1.26.1"
    }
    signingConfigs {
        create("own") {
            storeFile = rootProject.file("../keys/android.keystore")
            storePassword = signing.getProperty("password")
            keyAlias = "linkagent"
            keyPassword = signing.getProperty("password")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.getByName("own")
        }
        debug { signingConfig = signingConfigs.getByName("own") }
    }
    lint { checkReleaseBuilds = false }
    buildFeatures { compose = true }
    testOptions { unitTests { isIncludeAndroidResources = true } }
}

dependencies {
    // The screens. Only the basic parts, without Google's ready-made look, which keeps the app small.
    implementation(platform("androidx.compose:compose-bom:2025.12.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.activity:activity-compose:1.12.1")
    // Draws the screens on the computer, to look at them without a phone.
    testImplementation("org.robolectric:robolectric:4.16")
    testImplementation("junit:junit:4.13.2")
    // Reads the pairing QR code. Has no dependencies of its own.
    implementation("com.google.zxing:core:3.6.0")
    // Push wake-ups through Play Services without a Firebase project or Google's library and its usage reporting.
    implementation("org.unifiedpush.android:embedded-fcm-distributor:3.1.0")
}
