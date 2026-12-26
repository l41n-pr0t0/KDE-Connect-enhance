// Knit phone app (ADR-044): our own Kotlin and Compose UI over the shared Rust core in
// core/ (built into src/main/jniLibs by build.sh).
import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application") version "9.5.3"
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21"
}

kotlin {
    compilerOptions { jvmTarget = JvmTarget.JVM_17 }
}

// Release signing from ../keystore.properties (never committed); without it, release builds are unsigned.
val keys = Properties().apply {
    rootProject.file("../keystore.properties").takeIf { it.exists() }?.inputStream()?.use { load(it) }
}

android {
    namespace = "io.github.l41n_pr0t0.klink"
    compileSdk = 37
    defaultConfig {
        applicationId = "io.github.l41n_pr0t0.klink"
        minSdk = 26
        targetSdk = 37
        versionCode = 3
        versionName = "0.3.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    signingConfigs {
        if (keys.isNotEmpty()) create("release") {
            storeFile = rootProject.file("../" + keys.getProperty("storeFile").removePrefix("../"))
            storePassword = keys.getProperty("storePassword")
            keyAlias = keys.getProperty("keyAlias")
            keyPassword = keys.getProperty("keyPassword")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false // the core is reached over JNI by name
            signingConfig = signingConfigs.findByName("release")
        }
    }
    buildFeatures { compose = true }
    // Android 13+ lists the languages of res/values-* under the app's settings.
    androidResources { generateLocaleConfig = true }
    // Every app icon of the logo sheet (phone/branding/make-icons.py); Settings picks one.
    sourceSets["main"].res.srcDir("branding/res")
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// TextsTest reads these files itself, so Gradle must rerun it when they change.
tasks.withType<Test>().configureEach {
    inputs.files(fileTree("src/main/res") { include("values*/strings.xml") }, "../desktop/klink/src/failure.rs", "../desktop/klink/src/unlock.rs")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

dependencies {
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.appcompat:appcompat:1.8.0") // the app's own language before Android 13
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.compose.material3:material3:1.4.0")
    implementation("androidx.compose.ui:ui:1.12.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // QR-code pairing scanner (pure ZXing, zero Google Play Services)
    implementation("androidx.camera:camera-core:1.4.2")
    implementation("androidx.camera:camera-camera2:1.4.2")
    implementation("androidx.camera:camera-lifecycle:1.4.2")
    implementation("androidx.camera:camera-view:1.4.2")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303") // Android's org.json is a stub in unit tests
}
