import org.jetbrains.kotlin.gradle.dsl.JvmTarget

/*
 * The engine as an Android library: the Rust core built for each kind of phone, and the same NewPipe extractor as on a
 * computer, in the app's own process. The versions are Noctorium-Mobile's.
 */
plugins {
    id("com.android.library") version "8.7.3"
    kotlin("android") version "2.1.21"
    kotlin("plugin.serialization") version "2.1.21"
}

android {
    namespace = "app.noctorium.engine"
    compileSdk = 35
    ndkVersion = "28.2.13676358"
    defaultConfig {
        minSdk = 26
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        consumerProguardFiles("consumer-rules.pro")
    }
    sourceSets["main"].kotlin.srcDir("../extractor/src/main/kotlin")
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("rust"))
    // 17, not Noctorium-Mobile's 11: NewPipe is written with records since 0.27, which are only made ready for Android at this.
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
        isCoreLibraryDesugaringEnabled = true
    }
    packaging.resources.excludes += setOf("META-INF/DEPENDENCIES", "META-INF/LICENSE*", "META-INF/NOTICE*")
}

kotlin {
    jvmToolchain(21)
    compilerOptions.jvmTarget = JvmTarget.JVM_17
}

// The computer's way in, through stdin and stdout.
tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach { exclude("**/Main.kt") }

dependencies {
    // Noctorium-Mobile's own: an app has one NewPipe, and its original engine stays on the version it knows.
    implementation("com.github.TeamNewPipe:NewPipeExtractor:v0.26.5")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs_nio:2.1.4")
    androidTestImplementation(kotlin("test"))
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

/** Android's name for a kind of processor, Rust's, and the NDK's compiler for it. */
val kinds = listOf(
    Triple("arm64-v8a", "aarch64-linux-android", "aarch64-linux-android"),
    Triple("armeabi-v7a", "armv7-linux-androideabi", "armv7a-linux-androideabi"),
    Triple("x86_64", "x86_64-linux-android", "x86_64-linux-android"),
)

/** Rust's Android targets unpacked by hand, for a Rust without rustup to add them to. */
val rustStd = File(System.getenv("NOCTORIUM_RUST_STD") ?: "$rootDir/../../.rust-android")
val windows = System.getProperty("os.name").startsWith("Windows")

val rust = kinds.map { (abi, target, clang) ->
    tasks.register<Exec>("rust-$abi") {
        val host = if (windows) "windows-x86_64" else if (System.getProperty("os.name").startsWith("Mac")) "darwin-x86_64" else "linux-x86_64"
        val bin = android.sdkDirectory.resolve("ndk/${android.ndkVersion}/toolchains/llvm/prebuilt/$host/bin")
        val compiler = bin.resolve("${clang}26-clang" + if (windows) ".cmd" else "").path
        val name = target.replace('-', '_')
        workingDir = rootDir.parentFile
        environment("CC_$name", compiler)
        environment("AR_$name", bin.resolve("llvm-ar" + if (windows) ".exe" else "").path)
        environment("CARGO_TARGET_${name.uppercase()}_LINKER", compiler)
        val std = rustStd.resolve("lib/rustlib/$target/lib")
        if (std.isDirectory) environment("CARGO_TARGET_${name.uppercase()}_RUSTFLAGS", "-L ${std.canonicalPath}")
        commandLine("cargo", "rustc", "--release", "--lib", "--crate-type", "cdylib", "--target", target)
        val from = workingDir.resolve("target/$target/release/libnoctorium_engine.so")
        val to = layout.buildDirectory.file("rust/$abi/libnoctorium_engine.so").get().asFile
        // Cargo decides for itself whether there is anything to do, and is quick to.
        doLast { from.copyTo(to, overwrite = true) }
    }
}

tasks.named("preBuild") { dependsOn(rust) }
