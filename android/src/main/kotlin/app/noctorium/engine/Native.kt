package app.noctorium.engine

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption

/** The Rust core: src/bridge.rs. */
internal object Native {
    init {
        val name = "noctorium_engine"
        val own = Native::class.java.getResource("/noctorium-engine/${platform()}/${System.mapLibraryName(name)}")
        // In an Android app the core is one of the app's own libraries; in the jar for computers it is inside the jar.
        if (own == null) System.loadLibrary(name) else System.load(unpack(own.readBytes(), System.mapLibraryName(name)).toString())
    }

    private fun platform(): String {
        val os = System.getProperty("os.name").orEmpty().lowercase()
        val arm = System.getProperty("os.arch").orEmpty().lowercase().let { it == "aarch64" || it.startsWith("arm") }
        return (if (os.startsWith("windows")) "windows" else if (os.startsWith("mac")) "macos" else "linux") + if (arm) "-arm64" else "-x64"
    }

    /**
     * Kept in the folder the app names, so it is written once and not at every start. Read back before it is used: what
     * is loaded is what is in the jar. Without a folder, a new one only this user can write to.
     */
    private fun unpack(bytes: ByteArray, name: String): Path {
        val folder = System.getProperty("noctorium.engine.folder")?.let(Path::of)?.also(Files::createDirectories)
            ?: Files.createTempDirectory("noctorium-engine")
        val digest = java.security.MessageDigest.getInstance("SHA-256").digest(bytes).take(6).joinToString("") { "%02x".format(it) }
        val file = folder.resolve("$digest-$name").toAbsolutePath()
        if (!Files.exists(file) || !Files.readAllBytes(file).contentEquals(bytes)) {
            val part = Files.createTempFile(folder, "engine", ".part")
            Files.write(part, bytes)
            Files.move(part, file, StandardCopyOption.REPLACE_EXISTING)
        }
        return file
    }

    @JvmStatic external fun create(): Long
    @JvmStatic external fun send(handle: Long, line: String)
    @JvmStatic external fun newpipe(handle: Long, line: String)
    @JvmStatic external fun next(handle: Long): String?
    @JvmStatic external fun close(handle: Long)
    @JvmStatic external fun free(handle: Long)
}
