import org.jetbrains.kotlin.gradle.dsl.JvmTarget

/*
 * The engine for a Kotlin app on a computer, in the app's own process: one jar with the Rust core for each kind of
 * computer and NewPipe inside it. The app brings Kotlin, kotlinx and OkHttp.
 */
plugins {
    kotlin("jvm") version "2.1.21"
    kotlin("plugin.serialization") version "2.1.21"
}

kotlin {
    jvmToolchain(21)
    compilerOptions.jvmTarget = JvmTarget.JVM_17
}
java.targetCompatibility = JavaVersion.VERSION_17

sourceSets.main {
    kotlin.srcDirs("../extractor/src/main/kotlin", "../android/src/main/kotlin")
    kotlin.exclude("**/Main.kt")
    // natives/noctorium-engine/<platform>/<library>, put there by `native` or by CI.
    resources.srcDir(layout.buildDirectory.dir("natives"))
}

dependencies {
    implementation("com.github.TeamNewPipe:NewPipeExtractor:v0.27.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    testImplementation(kotlin("test"))
}

/** This computer's own core, built here. */
val native by tasks.registering(Exec::class) {
    val os = System.getProperty("os.name").lowercase()
    val arm = System.getProperty("os.arch").lowercase().let { it == "aarch64" || it.startsWith("arm") }
    val platform = (if (os.startsWith("windows")) "windows" else if (os.startsWith("mac")) "macos" else "linux") + if (arm) "-arm64" else "-x64"
    val library = System.mapLibraryName("noctorium_engine")
    workingDir = rootDir.parentFile
    // Nothing to install beside it on Windows.
    if (os.startsWith("windows")) environment("RUSTFLAGS", "-C target-feature=+crt-static")
    commandLine("cargo", "rustc", "--release", "--lib", "--crate-type", "cdylib")
    val from = workingDir.resolve("target/release/$library")
    val to = layout.buildDirectory.file("natives/noctorium-engine/$platform/$library").get().asFile
    doLast { from.copyTo(to, overwrite = true) }
}
// CI brings every computer's, and passes this.
if (!providers.gradleProperty("nativesHere").isPresent) tasks.processResources { dependsOn(native) }

tasks.jar {
    archiveFileName = "noctorium-engine.jar"
    duplicatesStrategy = DuplicatesStrategy.EXCLUDE
    val theirs = listOf("kotlin-stdlib", "kotlinx-", "okhttp-", "okio", "annotations-")
    from(configurations.runtimeClasspath.map { files -> files.filter { f -> theirs.none { f.name.startsWith(it) } }.map(::zipTree) })
    exclude("META-INF/*.SF", "META-INF/*.DSA", "META-INF/*.RSA", "module-info.class", "META-INF/versions/*/module-info.class")
}

tasks.test {
    useJUnitPlatform()
    testLogging.showStandardStreams = true
    // The services themselves, asked for: -Plive
    if (providers.gradleProperty("live").isPresent) systemProperty("live", "true")
    systemProperty("noctorium.engine.folder", layout.buildDirectory.dir("engine").get().asFile.path)
}
